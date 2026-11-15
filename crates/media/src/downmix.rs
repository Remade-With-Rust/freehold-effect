//! Stereo downmix of multichannel audio, shared by preview, waveform and export mixdown (they
//! all read footage audio through `MediaPool::audio_samples`).
//!
//! The matrix is the usual ITU-R BS.775 one: front L/R at unity, the centre and every surround
//! or back channel at −3 dB (1/√2) into both sides' own side (centre into both), the low
//! frequency effects channel left out (as ffmpeg's and swresample's default, `lfe_mix_level` 0;
//! not verified against Adobe's documentation, which does not state it). A back-centre channel
//! reaches both sides at −6 dB. The whole matrix is then scaled by one fixed gain, the reciprocal
//! of the largest row sum (ffmpeg's default normalisation), so that full-scale input can never
//! exceed full scale: 5.1 is scaled by 1/(1 + 0.707 + 0.707). Mono stays duplicated at unity and
//! stereo is untouched.
//!
//! A decoded channel's gains come from where it plays. WAVE / SMPTE order by channel count is what
//! FilmCraft's AC-3, PCM, FLAC and Opus readers deliver: 3 = L R C, 4 = quad L R Ls Rs,
//! 5 = L R C Ls Rs, 6 = L R C LFE Ls Rs, 7 = L R C LFE Cs Ls Rs, 8 = L R C LFE Lb Rb Ls Rs. AAC
//! arrives in an order its configuration decides ([`aac_order`]). More than 8 channels in WAVE
//! order carry no known layout: only the first two (front L/R) are used.
//!
//! House (Remade With Rust): FilmCraft's house branch decodes AAC with rusty_aac, which puts the
//! channels out in FFmpeg's order (the elements' speaker positions sorted by the WAVE channel
//! mask), not craft-audio's element order. So the configuration is read with rusty_aac's own
//! parser and the output order comes from rusty_aac's layout code
//! (`rusty_aac::decode::layout`), the code its decoder uses.

use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use rusty_aac::config::{Pce, StreamConfig};
use rusty_aac::decode::layout::{self as lay, OutputConfig, Tag};

/// A source channel's contribution to the left and right outputs, before normalisation.
pub type Pair = [f32; 2];

const FL: Pair = [1.0, 0.0];
const FR: Pair = [0.0, 1.0];
const FC: Pair = [FRAC_1_SQRT_2, FRAC_1_SQRT_2];
const LFE: Pair = [0.0, 0.0];
const SL: Pair = [FRAC_1_SQRT_2, 0.0];
const SR: Pair = [0.0, FRAC_1_SQRT_2];
const CS: Pair = [0.5, 0.5];

/// AAC channel configuration 7 as rusty_aac decodes it (FFmpeg's 7.1: L R C LFE Lb Rb Ls Rs; the
/// second pair is a surround, as FFmpeg reads configuration 7 unless asked to be strict).
#[cfg(test)]
const CONFIG_7: [Pair; 8] = [FL, FR, FC, LFE, SL, SR, SL, SR];

/// `raw` scaled by the reciprocal of its larger row sum when that exceeds 1 (more than two
/// channels): full-scale input can never exceed full scale.
fn normalised(raw: &[Pair]) -> Vec<Pair> {
    let mut out = raw.to_vec();
    let peak = out.iter().map(|g| g[0]).sum::<f32>().max(out.iter().map(|g| g[1]).sum::<f32>());
    // Mono is deliberately left at unity on both sides; so is anything already within range.
    if out.len() > 2 && peak > 1.0 {
        for g in &mut out {
            g[0] /= peak;
            g[1] /= peak;
        }
    }
    out
}

/// The per-channel `[left, right]` gains for `count` channels in WAVE / SMPTE order, normalised.
/// Empty for zero channels.
pub fn stereo_gains(count: usize) -> Vec<Pair> {
    let raw: &[Pair] = match count {
        0 => &[],
        1 => &[[1.0, 1.0]],
        2 => &[FL, FR],
        3 => &[FL, FR, FC],
        4 => &[FL, FR, SL, SR],
        5 => &[FL, FR, FC, SL, SR],
        6 => &[FL, FR, FC, LFE, SL, SR],
        7 => &[FL, FR, FC, LFE, CS, SL, SR],
        8 => &[FL, FR, FC, LFE, SL, SR, SL, SR],
        _ => &[FL, FR],
    };
    let mut raw = raw.to_vec();
    // Channels beyond a known layout (more than 8) are silent.
    raw.resize(count, [0.0, 0.0]);
    normalised(&raw)
}

/// Where a source's decoded channels play.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Order {
    /// WAVE / SMPTE by channel count: PCM, FLAC, AC-3, Opus and the rest.
    #[default]
    Wav,
    /// AAC whose configuration wasn't read: by channel count as the configurations 1 to 7 decode
    /// (exact for ADTS, which can signal no other configuration FilmCraft decodes), 7 channels as
    /// configuration 11.
    Aac,
    /// Each decoded channel's gains, before normalisation.
    Speakers(Arc<[Pair]>),
}

/// How FilmCraft's decoder (rusty_aac, house) hands over AAC with the configuration `asc`: each
/// element's channels where they play, in rusty_aac's output order.
pub fn aac_order(asc: &StreamConfig) -> Order {
    let (map, element_order) = match (asc.channel_config, &asc.pce) {
        // Mono and stereo: as they come (mono on both sides at unity).
        (1 | 2, _) => return Order::Wav,
        (0, Some(pce)) => (lay::pce_layout(pce), ffmpeg_pce(pce)),
        (cc, _) => match lay::default_layout(cc, false) {
            Some(map) => (map, None),
            None => return Order::Aac,
        },
    };
    layout_speakers(map, element_order.as_deref(), asc.ps).map_or(Order::Aac, |s| Order::Speakers(s.into()))
}

/// The speakers of the channels rusty_aac puts out for the element rows `map`. Each element's
/// channels play by position, in bitstream (element) order: a front pair left and right, a front
/// single the centre, side and back pairs surrounds, a side or back single a back centre, an LFE
/// element the LFE; `element_order` replaces that list where it is given. They are then put in
/// the order rusty_aac's decoder outputs them ([`OutputConfig::configure`]). `None` when the
/// layout has no channel.
fn layout_speakers(map: Vec<Tag>, element_order: Option<&[Pair]>, ps: bool) -> Option<Vec<Pair>> {
    // Element order: (type, instance, sub-channel) -> speaker, instances numbered as `configure` does.
    let mut counts = [0u8; 4];
    let mut keyed: Vec<((u8, u8, u8), Pair)> = Vec::new();
    for r in &map {
        let ty = usize::from(r.syn_ele & 3);
        let iid = counts[ty] & 15;
        counts[ty] = counts[ty].saturating_add(1);
        if r.pos == lay::POS_OFF || r.syn_ele == lay::TYPE_CCE {
            continue;
        }
        let pair = r.syn_ele == lay::TYPE_CPE || (r.syn_ele == lay::TYPE_SCE && ps);
        let speakers: &[Pair] = match (r.syn_ele, r.pos, pair) {
            (lay::TYPE_LFE, ..) | (_, lay::POS_LFE, _) => &[LFE],
            (_, lay::POS_FRONT, true) => &[FL, FR],
            (_, lay::POS_FRONT, false) => &[FC],
            (_, _, true) => &[SL, SR],
            (_, _, false) => &[CS],
        };
        for (sub, s) in speakers.iter().enumerate() {
            keyed.push(((r.syn_ele, iid, sub as u8), *s));
        }
    }
    if let Some(order) = element_order
        && order.len() == keyed.len()
    {
        for (k, s) in keyed.iter_mut().zip(order) {
            k.1 = *s;
        }
    }
    let out = OutputConfig::configure(map, ps);
    let speakers: Vec<Pair> = out.outputs.iter().map(|o| keyed.iter().find(|k| k.0 == *o).map_or([0.0, 0.0], |k| k.1)).collect();
    (!speakers.is_empty()).then_some(speakers)
}

/// ffmpeg's encoder's channels, in element order, for the PCE structures it misplaces (below):
/// it names itself in the PCE's comment.
fn ffmpeg_pce(pce: &Pce) -> Option<Vec<Pair>> {
    if !(pce.comment.starts_with(b"Lavc") && pce.lfe.is_empty()) {
        return None;
    }
    let pairs = |els: &[rusty_aac::config::PceElement]| els.iter().map(|e| e.is_cpe).collect::<Vec<_>>();
    let (front, side, back) = (pairs(&pce.front), pairs(&pce.side), pairs(&pce.back));
    FFMPEG_PCE.iter().find(|(f, s, b, _)| *f == front.as_slice() && *s == side.as_slice() && *b == back.as_slice()).map(|(.., sp)| sp.to_vec())
}

/// ffmpeg's encoder fills a program config element's elements with its layout's channels in its
/// own order (L R C LFE …), and for these structures that order doesn't match the element
/// positions: an LFE in a side SCE, a back centre in a side pair. Front, side and back element
/// types (`true` for a pair) and the channels of the ffmpeg layout with that structure (the first
/// ffmpeg 8.1 lists, where several share it: 6.1 for 6.1(back) and 6.1(front), 7.1(wide) for
/// 7.1(wide-side)).
const FFMPEG_PCE: [(&[bool], &[bool], &[bool], &[Pair]); 6] = [
    (&[true, false], &[false], &[false], &[FL, FR, FC, LFE, CS]),
    (&[true, false], &[false], &[true], &[FL, FR, FC, LFE, SL, SR]),
    (&[true, false], &[true], &[false], &[FL, FR, FC, CS, SL, SR]),
    (&[true, false], &[false], &[true, false], &[FL, FR, FC, LFE, CS, SL, SR]),
    (&[true, false], &[false], &[true, true], &[FL, FR, FC, LFE, SL, SR, FL, FR]),
    (&[true, false], &[true], &[true, false], &[FL, FR, FC, SL, SR, CS, SL, SR]),
];

/// The channels of a PCE layout as rusty_aac decodes it (ffmpeg's for its misplaced structures
/// above, otherwise by position), in rusty_aac's output order.
#[cfg(test)]
fn pce_speakers(pce: &Pce) -> Vec<Pair> {
    layout_speakers(lay::pce_layout(pce), ffmpeg_pce(pce).as_deref(), false).unwrap_or_default()
}

/// The speakers of AAC channel configuration `cc` as rusty_aac decodes it.
fn config_speakers(cc: u8) -> Option<Vec<Pair>> {
    layout_speakers(lay::default_layout(cc, false)?, None, false)
}

/// The gains for `count` channels arriving in `order`. FilmCraft decodes as many channels as the
/// container names, the first ones of the layout where that is fewer (MPEG-TS LATM names 7 of
/// configuration 7's 8, ffmpeg 4.2 MP4s 2 of a PCE's); more go by count.
pub fn decoded_gains(count: usize, order: &Order) -> Vec<Pair> {
    match order {
        Order::Speakers(s) if count <= s.len() => normalised(s.get(..count).unwrap_or_default()),
        // By count as the configurations decode (7 channels: configuration 11).
        Order::Aac if (3..=8).contains(&count) => {
            let cc = match count {
                7 => 11,
                8 => 7,
                n => n as u8,
            };
            config_speakers(cc).map_or_else(|| stereo_gains(count), |s| normalised(&s))
        }
        _ => stereo_gains(count),
    }
}

/// Downmix planar `channels` arriving in `order` to interleaved stereo in `out` (`out.len() / 2`
/// frames); frames a channel is too short for count as silence, extra frames in `out` stay as
/// they are.
pub fn downmix_into(channels: &[Vec<f32>], order: &Order, out: &mut [f32]) {
    for (ch, g) in channels.iter().zip(&decoded_gains(channels.len(), order)) {
        if g[0] == 0.0 && g[1] == 0.0 {
            continue;
        }
        for (o, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(ch) {
            o[0] += v * g[0];
            o[1] += v * g[1];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_channel_count_has_a_bounded_defined_matrix() {
        let pce = Order::Speakers([FL, FR, FC, FC, SL, SR, SL, SR, CS, LFE].into());
        for order in [Order::Wav, Order::Aac, Order::Speakers(CONFIG_7.into()), pce] {
            for n in 0..40usize {
                let g = decoded_gains(n, &order);
                assert_eq!(g.len(), n);
                let (l, r) = (g.iter().map(|p| p[0]).sum::<f32>(), g.iter().map(|p| p[1]).sum::<f32>());
                if n > 2 {
                    assert!(l <= 1.0001 && r <= 1.0001, "{n} channels ({order:?}): {l} {r}");
                    assert!(l > 0.0 && r > 0.0);
                }
            }
        }
    }

    /// AudioSpecificConfigs as ffmpeg 8.1 and FilmCraft's encoder write them (48 kHz AAC-LC).
    const PCE_FFMPEG_61: &str = "118004c848002000c4400d4c61766336322e32382e31303256e500";
    const PCE_FILMCRAFT_61: &str = "118004c845000108840000";

    fn order(hex: &str) -> Order {
        let asc: Vec<u8> = (0..hex.len() / 2).filter_map(|i| hex.get(2 * i..2 * i + 2).and_then(|b| u8::from_str_radix(b, 16).ok())).collect();
        aac_order(&rusty_aac::config::parse(&asc).expect("an AudioSpecificConfig"))
    }

    /// An AAC-LC AudioSpecificConfig at 48 kHz with channel configuration `cc`, read by rusty_aac.
    fn lc(cc: u8) -> StreamConfig {
        rusty_aac::config::parse(&[(2 << 3) | (3 >> 1), ((3 & 1) << 7) | (cc << 3)]).expect("an AudioSpecificConfig")
    }

    /// `v` sorted, to compare which speakers a layout has whatever their order.
    fn sorted(mut v: Vec<Pair>) -> Vec<Pair> {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v
    }

    fn speakers(order: &Order) -> Vec<Pair> {
        match order {
            Order::Speakers(s) => s.to_vec(),
            o => panic!("{o:?} names no speakers"),
        }
    }

    #[test]
    fn aac_order_follows_the_channel_configuration() {
        // rusty_aac (house) decodes in FFmpeg's order: WAVE channel-mask order.
        assert_eq!(speakers(&aac_order(&lc(3))), [FL, FR, FC]);
        assert_eq!(speakers(&aac_order(&lc(4))), [FL, FR, FC, CS]);
        assert_eq!(speakers(&aac_order(&lc(5))), [FL, FR, FC, SL, SR]);
        assert_eq!(speakers(&aac_order(&lc(6))), [FL, FR, FC, LFE, SL, SR]);
        assert_eq!(speakers(&aac_order(&lc(7))), CONFIG_7);
        assert_eq!(speakers(&aac_order(&lc(11))), [FL, FR, FC, LFE, SL, SR, CS]);
        assert_eq!(speakers(&aac_order(&lc(12))), [FL, FR, FC, LFE, SL, SR, SL, SR]);
        // The PCEs keep each element's speakers (element order below), in rusty_aac's output order.
        assert_eq!(sorted(speakers(&order(PCE_FFMPEG_61))), sorted(vec![FL, FR, FC, LFE, CS, SL, SR]), "ffmpeg's 6.1 carries the LFE in a side SCE");
        assert_eq!(sorted(speakers(&order(PCE_FILMCRAFT_61))), sorted(vec![FC, FL, FR, SL, SR, CS, LFE]), "a centre-first PCE by position");
        assert_eq!(speakers(&order(PCE_FILMCRAFT_61))[..3], [FL, FR, FC], "fronts first, as FFmpeg orders them");
    }

    #[test]
    fn only_ffmpeg_pce_structures_it_misplaces_take_its_channel_order() {
        use rusty_aac::config::PceElement;
        let el = |els: &[(bool, u8)]| els.iter().map(|&(is_cpe, tag)| PceElement { is_cpe, tag }).collect::<Vec<_>>();
        let pce = |comment: &[u8], side: Vec<(bool, u8)>, lfe: Vec<u8>| Pce {
            front: el(&[(true, 0), (false, 0)]),
            side: el(&side),
            back: el(&[(true, 1)]),
            lfe,
            comment: comment.to_vec(),
            ..Default::default()
        };
        // Element order in each case, compared whatever the output order.
        // 5.1(side): ffmpeg's LFE sits in the side SCE
        assert_eq!(sorted(pce_speakers(&pce(b"Lavc58.54.100", vec![(false, 1)], vec![]))), sorted(vec![FL, FR, FC, LFE, SL, SR]));
        // the same structure from another encoder: a back centre by position
        assert_eq!(sorted(pce_speakers(&pce(b"", vec![(false, 1)], vec![]))), sorted(vec![FL, FR, FC, CS, SL, SR]));
        // 7.0: ffmpeg's order matches the positions
        assert_eq!(sorted(pce_speakers(&pce(b"Lavc62.28.102", vec![(true, 2)], vec![]))), sorted(vec![FL, FR, FC, SL, SR, SL, SR]));
        // a real LFE element is never ffmpeg's misplaced one
        assert_eq!(sorted(pce_speakers(&pce(b"Lavc62.28.102", vec![(false, 1)], vec![0]))), sorted(vec![FL, FR, FC, CS, SL, SR, LFE]));
    }

    #[test]
    fn a_decode_of_fewer_channels_takes_the_first_of_the_layout_and_more_go_by_count() {
        assert_eq!(decoded_gains(2, &order(PCE_FILMCRAFT_61)), [FL, FR]);
        assert_eq!(decoded_gains(7, &Order::Speakers(CONFIG_7.into())), normalised(&CONFIG_7[..7]));
        assert_eq!(decoded_gains(9, &Order::Speakers(CONFIG_7.into())), stereo_gains(9));
        assert_eq!(decoded_gains(4, &Order::Aac), normalised(&[FL, FR, FC, CS]));
        assert_eq!(decoded_gains(8, &Order::Aac), normalised(&CONFIG_7));
        for n in [3, 5, 6] {
            assert_eq!(decoded_gains(n, &Order::Aac), stereo_gains(n), "{n} channels");
        }
        // 7 channels as configuration 11 (6.1 with a back centre): FFmpeg puts the back centre last.
        assert_eq!(decoded_gains(7, &Order::Aac), normalised(&[FL, FR, FC, LFE, SL, SR, CS]));
    }

    #[test]
    fn five_one_matches_the_bs775_matrix() {
        let k = 1.0 / (1.0 + 2.0 * FRAC_1_SQRT_2);
        let g = stereo_gains(6);
        assert!((g[0][0] - k).abs() < 1e-6 && g[0][1] == 0.0);
        assert!((g[2][0] - k * FRAC_1_SQRT_2).abs() < 1e-6 && (g[2][1] - k * FRAC_1_SQRT_2).abs() < 1e-6);
        assert_eq!(g[3], [0.0, 0.0], "LFE is left out");
        assert!((g[4][0] - k * FRAC_1_SQRT_2).abs() < 1e-6 && g[4][1] == 0.0);
        assert!((g[5][1] - k * FRAC_1_SQRT_2).abs() < 1e-6 && g[5][0] == 0.0);
    }

    #[test]
    fn mono_and_stereo_are_untouched_and_wide_layouts_use_the_front_pair() {
        assert_eq!(stereo_gains(1), vec![[1.0, 1.0]]);
        assert_eq!(stereo_gains(2), vec![FL, FR]);
        let g = stereo_gains(12);
        assert_eq!((g[0], g[1], g[2]), (FL, FR, [0.0, 0.0]));
    }

    #[test]
    fn ragged_and_empty_input_never_panics() {
        let mut out = vec![0.0; 8];
        downmix_into(&[], &Order::Wav, &mut out);
        downmix_into(&[vec![1.0; 100], vec![1.0; 2], vec![], vec![1.0; 3], vec![1.0; 1], vec![1.0]], &Order::Aac, &mut out);
        assert!(out.iter().all(|v| v.is_finite()));
        let mut none: [f32; 0] = [];
        downmix_into(&vec![vec![1.0; 3]; 7], &Order::Speakers(CONFIG_7.into()), &mut none);
    }
}

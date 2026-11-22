//! AAC in the MPEG-4 movies on rusty_aac 2.1's streaming encoder (as Freehold Film -3): access units
//! come out while the export runs; the edit list trims the encoder's priming and padding, so the sound
//! lasts exactly the range and the picture with it; decoded by rusty_aac (FilmCraft's decoder, which
//! Effect imports AAC with) and by craft-audio's decoder (an independent one), the sound matches a WAV
//! export of the same range with no lag.

use std::sync::{Arc, Mutex};

use effectcraft_project::render_queue::{AudioFormat, AudioOutput, OutputFormat, OutputModule, RenderSettings, TimeSpan};
use effectcraft_project::{Comp, Footage, FootageKind, ItemId, ItemKind, LayerSource, Project, build};
use effectcraft_raster::Image;
use effectcraft_render::FootageSource;
use effectcraft_time::{FrameRate, Tick};

use crate::encode::AacEncoder;
use crate::{Job, JobOptions, Sink, export};

/// Tone frequency of each channel (L, R).
const HZ: [f64; 2] = [500.0, 700.0];

/// Channel `c` at sample `i` of `rate`: a 0.25-amplitude sine with a slow swell, plus a quieter
/// rising sweep, so the encoder sees more than a steady tone and a lag search can't mistake one
/// period of the tone for the next (700 Hz is exactly 63 samples at 44.1 kHz).
fn tone(c: usize, i: i64, rate: u32) -> f32 {
    use std::f64::consts::PI;
    let t = i as f64 / f64::from(rate);
    let swell = 0.6 + 0.4 * (2.0 * PI * 0.7 * t).sin();
    let (f0, k) = (200.0 + 150.0 * c as f64, 300.0);
    (0.25 * swell * (2.0 * PI * HZ[c] * t).sin() + 0.1 * (2.0 * PI * (f0 * t + 0.5 * k * t * t)).sin()) as f32
}

/// Footage whose sound is the two tones (left, right) at any rate asked for; no picture.
struct Tones;

impl FootageSource for Tones {
    fn frame(&self, _: ItemId, _: &Footage, _: Tick) -> Option<Arc<Image>> {
        None
    }
    fn audio(&self, _: ItemId, _: &Footage, start: Tick, frames: usize, rate: u32) -> Option<Vec<f32>> {
        let index = start.to_units_floor(i64::from(rate));
        Some((0..frames as i64).flat_map(|o| [tone(0, index + o, rate), tone(1, index + o, rate)]).collect())
    }
}

/// A 64×48 comp at 30 fps, `frames` long, holding one sound layer of the tones.
fn project(frames: i64) -> (Project, ItemId) {
    let rate = FrameRate::new(30, 1);
    let mut p = Project::default();
    let duration = rate.tick_of(frames);
    let footage = Footage { path: "tones.wav".into(), kind: FootageKind::Audio, duration: rate.tick_of(frames + 30), has_audio: true, ..Default::default() };
    let item = p.add_item("Tones", Default::default(), None, ItemKind::Footage(footage));
    let mut comp = Comp::new(64, 48, rate, duration);
    comp.layers.push(build::layer(&mut p, &comp, "Tones", LayerSource::Footage { item }, (64, 48), None));
    let comp = p.add_item("Comp", Default::default(), None, ItemKind::Comp(comp.into()));
    (p, comp)
}

/// Runs the export into memory: the report, or the error, and every file the sink was handed.
fn run(p: &Project, comp: ItemId, om: &OutputModule, name: &str) -> (crate::Result<crate::Report>, Vec<(String, Vec<u8>)>) {
    let settings = RenderSettings { time_span: TimeSpan::LengthOfComp, ..Default::default() };
    let files: Arc<Mutex<Vec<(String, Vec<u8>)>>> = Default::default();
    let got = files.clone();
    let sink: Box<Sink> = Box::new(move |n: &str, b: Vec<u8>| got.lock().unwrap().push((n.into(), b)));
    let job = Job {
        project: p,
        footage: &Tones,
        expr: None,
        accel: None,
        comp,
        settings: &settings,
        output: om,
        path: name,
        sink: Some(&*sink),
        nested_switches: true,
        options: JobOptions::default(),
    };
    let r = export(&job, &mut |_| true);
    let files = std::mem::take(&mut *files.lock().unwrap());
    (r, files)
}

fn module(format: OutputFormat, rate: u32, channels: u32) -> OutputModule {
    let mut om = OutputModule::for_format(format);
    om.audio = AudioOutput::On;
    om.audio_sample_rate = rate;
    om.audio_channels = channels as u8;
    om.audio_format = AudioFormat::F32;
    om
}

/// The one file the export wrote, by extension.
fn file(files: &[(String, Vec<u8>)], ext: &str) -> Vec<u8> {
    files.iter().find(|(n, _)| n.ends_with(ext)).unwrap_or_else(|| panic!("no {ext} among {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>())).1.clone()
}

/// A float WAV's samples, planar.
fn read_wav(b: &[u8]) -> Vec<Vec<f32>> {
    let find = |id: &[u8]| {
        let mut at = 12;
        while at + 8 <= b.len() {
            let len = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
            if &b[at..at + 4] == id {
                return (at + 8, len);
            }
            at += 8 + len + (len & 1);
        }
        panic!("no {} chunk", String::from_utf8_lossy(id));
    };
    let (fmt, _) = find(b"fmt ");
    assert_eq!(u16::from_le_bytes([b[fmt], b[fmt + 1]]), 3, "float PCM");
    let channels = usize::from(u16::from_le_bytes([b[fmt + 2], b[fmt + 3]]));
    let (data, len) = find(b"data");
    let frames = len / (4 * channels);
    let mut out = vec![Vec::with_capacity(frames); channels];
    for f in 0..frames {
        for (c, plane) in out.iter_mut().enumerate() {
            let at = data + 4 * (f * channels + c);
            plane.push(f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]));
        }
    }
    out
}

/// A movie's AAC track (its access units, AudioSpecificConfig, edit list), the movie timescale and
/// duration, and the picture's presented duration (movie timescale).
struct Movie {
    units: Vec<Vec<u8>>,
    asc: Vec<u8>,
    edits: Vec<filmcraft_isobmff::Edit>,
    movie_timescale: u32,
    movie_duration: u64,
    picture: u64,
}

fn movie(bytes: Vec<u8>) -> Movie {
    let file = filmcraft_isobmff::open(bytes.clone()).unwrap();
    let (ti, t) = file.tracks.iter().enumerate().find(|(_, t)| matches!(t.entries[0].codec, filmcraft_isobmff::CodecConfig::Aac(_))).expect("an AAC track");
    let filmcraft_isobmff::CodecConfig::Aac(cfg) = &t.entries[0].codec else { panic!("the AAC track found above has an AAC entry") };
    let video = file.tracks.iter().find(|t| matches!(t.kind, filmcraft_isobmff::TrackKind::Video)).expect("a picture track");
    let picture = if video.edits.is_empty() { video.tkhd_duration } else { video.edits.iter().map(|e| e.segment_duration).sum() };
    Movie {
        units: (0..t.samples.len()).map(|i| file.read_sample(&bytes, ti, i).unwrap()).collect(),
        asc: cfg.asc.clone(),
        edits: t.edits.clone(),
        movie_timescale: file.timescale,
        movie_duration: file.duration,
        picture,
    }
}

/// Decoded by rusty_aac, planar.
fn decode_rusty(m: &Movie) -> Vec<Vec<f32>> {
    let mut dec = rusty_aac::AacDecoder::with_config_bytes(&m.asc).unwrap();
    let mut out: Vec<Vec<f32>> = Vec::new();
    for u in &m.units {
        let d = dec.decode(u, None).unwrap();
        let ch = usize::from(d.channels);
        out.resize(ch, Vec::new());
        for (i, s) in d.samples.iter().enumerate() {
            out[i % ch].push(*s);
        }
    }
    out
}

/// Decoded by craft-audio's decoder, planar.
fn decode_craft(m: &Movie) -> Vec<Vec<f32>> {
    let mut dec = craft_audio::aac::Decoder::new(&m.asc).unwrap();
    let mut out: Vec<Vec<f32>> = Vec::new();
    for u in &m.units {
        let d = dec.decode(u).unwrap();
        out.resize(d.len(), Vec::new());
        out.iter_mut().zip(d).for_each(|(a, b)| a.extend(b));
    }
    out
}

/// The presentation the edit list selects: `[media_time, media_time + duration)` of each channel.
fn trim(decoded: &[Vec<f32>], m: &Movie, rate: u32) -> Vec<Vec<f32>> {
    assert_eq!(m.edits.len(), 1, "one edit: {:?}", m.edits);
    let e = m.edits[0];
    assert_eq!(m.movie_timescale, rate, "the movie counts in samples, so the edit is exact");
    let (start, len) = (e.media_time as usize, e.segment_duration as usize);
    decoded.iter().map(|c| c[start..start + len].to_vec()).collect()
}

/// Signal-to-noise ratio of `got` against `want` in dB, over every channel.
fn snr_db(got: &[Vec<f32>], want: &[Vec<f32>]) -> f64 {
    let (mut sig, mut err) = (0.0f64, 0.0f64);
    for (g, w) in got.iter().zip(want) {
        for (a, b) in g.iter().zip(w) {
            sig += f64::from(*b) * f64::from(*b);
            err += (f64::from(*a) - f64::from(*b)).powi(2);
        }
    }
    10.0 * (sig / err.max(1e-30)).log10()
}

/// The shift of `got` against `want` (in samples, within ±`span`) with the least squared difference.
fn best_lag(got: &[f32], want: &[f32], span: i64) -> i64 {
    let n = want.len().min(got.len()) as i64;
    let sse = |lag: i64| -> f64 {
        let mut s = 0.0f64;
        for i in span..n - span {
            s += (f64::from(want[i as usize]) - f64::from(got[(i + lag) as usize])).powi(2);
        }
        s
    };
    (-span..=span).min_by(|a, b| sse(*a).total_cmp(&sse(*b))).unwrap()
}

/// Exports 39 frames (1.3 s: not a whole number of AAC frames) as a movie and as a WAV, and checks
/// the movie's sound against the WAV.
fn check_movie(format: OutputFormat, rate: u32, channels: u32, min_snr: f64) {
    let (p, comp) = project(39);
    let samples = (13 * rate / 10) as usize;
    let (wav, wav_files) = run(&p, comp, &module(OutputFormat::Wav, rate, channels), "ref.wav");
    wav.unwrap();
    let reference = read_wav(&file(&wav_files, ".wav"));
    assert_eq!((reference.len(), reference[0].len()), (channels as usize, samples), "the WAV export holds the range");
    let (r, files) = run(&p, comp, &module(format, rate, channels), "a.mp4");
    assert!(r.unwrap().audio, "{format:?}: the movie has sound");
    let m = movie(file(&files, ".mp4"));
    // priming (1024) + the range + padding, in whole frames
    assert_eq!(m.units.len(), samples.div_ceil(1024) + 1, "{format:?} {rate} Hz × {channels}: access units");
    assert_eq!(
        m.edits,
        vec![filmcraft_isobmff::Edit { segment_duration: samples as u64, media_time: 1024, media_rate: 0x1_0000 }],
        "{format:?}: the edit trims priming and padding"
    );
    assert_eq!(m.movie_timescale, rate, "{format:?}: the movie counts in samples");
    assert_eq!(m.picture, samples as u64, "{format:?}: the picture lasts the range, from the same start as the sound");
    assert_eq!(m.movie_duration, samples as u64, "{format:?}: the movie lasts the range, not the padding");
    for (who, decoded) in [("rusty_aac", decode_rusty(&m)), ("craft-audio", decode_craft(&m))] {
        assert_eq!(decoded.len(), channels as usize, "{who}: channels");
        assert_eq!(decoded[0].len(), m.units.len() * 1024, "{who}: 1024 samples per unit");
        let shown = trim(&decoded, &m, rate);
        assert_eq!(shown[0].len(), samples, "{who}: exactly the range after trimming");
        for c in 0..channels as usize {
            assert_eq!(best_lag(&shown[c], &reference[c], 2048), 0, "{format:?} {who}: channel {c} has no lag against the WAV export");
        }
        let snr = snr_db(&shown, &reference);
        eprintln!("{format:?} {rate} Hz × {channels}, {who}: SNR {snr:.2} dB against the WAV export");
        assert!(snr > min_snr, "{format:?} {who}: SNR {snr:.2} dB");
    }
}

#[test]
fn an_h264_movies_aac_presents_exactly_the_range_and_matches_the_wav_export() {
    check_movie(OutputFormat::H264, 48_000, 2, 25.0);
    check_movie(OutputFormat::H264, 48_000, 1, 25.0);
    check_movie(OutputFormat::H264, 44_100, 2, 25.0);
}

#[test]
fn hevc_and_av1_movies_trim_their_aac_the_same_way() {
    check_movie(OutputFormat::Hevc, 48_000, 2, 25.0);
    check_movie(OutputFormat::Av1, 48_000, 2, 25.0);
}

#[test]
fn a_movie_at_22_05_khz_carries_aac_at_what_a_frame_holds() {
    // 160 kbps per channel is more than an AAC frame holds at 22.05 kHz: craft-audio's encoder
    // refused the export; the bitrate is now capped at 6 bits per sample and channel
    check_movie(OutputFormat::H264, 22_050, 2, 20.0);
}

#[test]
fn access_units_come_out_while_the_export_runs() {
    let rate = 48_000u32;
    let mut enc = AacEncoder::new(rate, 2, 320_000).unwrap();
    assert_eq!(enc.priming(), 1024);
    let seconds = 10usize;
    let mut during = 0;
    for k in 0..seconds {
        let chunk: Vec<Vec<f32>> = (0..2).map(|c| (0..i64::from(rate)).map(|i| tone(c, k as i64 * i64::from(rate) + i, rate)).collect()).collect();
        let refs: Vec<&[f32]> = chunk.iter().map(Vec::as_slice).collect();
        during += enc.encode(&refs).unwrap().len();
        // two frames behind the input at most, plus the priming frame
        let pushed = (k + 1) * rate as usize;
        assert!(during + 3 >= pushed / 1024, "after {} s: {during} access units", k + 1);
    }
    let tail = enc.flush().unwrap().len();
    assert!(tail <= 4, "{tail} access units left for the end");
    assert_eq!(during + tail, (seconds * rate as usize).div_ceil(1024) + 1);
}

#[test]
fn aac_refuses_rates_and_channel_counts_it_cannot_write_before_any_file() {
    for (rate, ch) in [(44_000, 2), (48_000, 6), (48_000, 0)] {
        assert!(AacEncoder::new(rate, ch, 320_000).is_err(), "{rate} Hz × {ch}");
    }
    // through the export: a movie at a rate AAC can't carry fails before any file is handed out
    let (p, comp) = project(6);
    let (r, files) = run(&p, comp, &module(OutputFormat::H264, 44_000, 2), "bad.mp4");
    assert!(r.is_err(), "44 kHz AAC is refused");
    // (the render log of the failure is written, as for any failed render)
    assert!(!files.iter().any(|f| f.0.ends_with(".mp4")), "no movie: {:?}", files.iter().map(|f| &f.0).collect::<Vec<_>>());
}

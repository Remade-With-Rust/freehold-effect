//! Rasteriser gate for the tiny-skia -> rusty_raster move (Freehold Effect round).
//!
//! `raster_gate hash` prints one FNV-1a hash per case: fill coverage, stroke outline geometry and stroke
//! coverage over a fixed set of shapes, transforms, fill rules, caps, joins and dashes. Run it on a build
//! with each rasteriser and diff the output.
//!
//! `raster_gate time <fill|stroke> <secs>` runs one "frame" (every case once) in a loop for about `secs`
//! seconds and prints the minimum frame time in ms (in-process `Instant`) and a checksum, so a runner can
//! pin the process and interleave two builds.

use effectcraft_geom::{Mat3, Vec2};
use effectcraft_path::{BezPath, Cap, FillRule, Join, PathEl, Polystar, StrokeStyle, ellipse, fill_coverage, polystar, rect, stroke_coverage, stroke_outline};
use std::time::Instant;

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as u32
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (self.next() as f64 / (1u64 << 31) as f64) * (hi - lo)
    }
}

fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x100000001b3);
    }
}

fn blobs(seed: u64, n: usize, w: f64, h: f64, s: f64) -> BezPath {
    let mut r = Lcg(seed);
    let mut p = BezPath::new();
    for _ in 0..n {
        let (cx, cy) = (r.f(0.0, w), r.f(0.0, h));
        p.move_to((cx + r.f(-s, s), cy + r.f(-s, s)));
        for _ in 0..3 {
            p.curve_to((cx + r.f(-s, s), cy + r.f(-s, s)), (cx + r.f(-s, s), cy + r.f(-s, s)), (cx + r.f(-s, s), cy + r.f(-s, s)));
        }
        p.close_path();
    }
    p
}

fn open_wave(seed: u64) -> BezPath {
    let mut r = Lcg(seed);
    let mut p = BezPath::new();
    p.move_to((20.0, 250.0));
    for i in 1..24 {
        let x = 20.0 + i as f64 * 20.0;
        p.quad_to((x - 10.0, r.f(60.0, 440.0)), (x, r.f(150.0, 350.0)));
    }
    p
}

fn shapes() -> Vec<(&'static str, Vec<BezPath>)> {
    let star = |pts: f64, round: f64| {
        polystar(Polystar { star: true, points: pts, pos: [256.0, 256.0], rotation: 13.0, inner: 80.0, outer: 220.0, inner_round: round, outer_round: round })
    };
    vec![
        ("rect", vec![rect([300.0, 180.0], [256.0, 256.0], 0.0)]),
        ("rect_round", vec![rect([300.0, 180.0], [256.0, 256.0], 40.0)]),
        ("ellipse", vec![ellipse([420.0, 260.0], [256.0, 256.0])]),
        ("star5", vec![star(5.0, 0.0)]),
        ("star12_round", vec![star(12.0, 35.0)]),
        (
            "polygon7",
            vec![polystar(Polystar {
                star: false,
                points: 7.0,
                pos: [250.0, 260.0],
                rotation: 0.0,
                inner: 0.0,
                outer: 200.0,
                inner_round: 0.0,
                outer_round: 20.0,
            })],
        ),
        ("overlap", vec![ellipse([300.0, 300.0], [200.0, 256.0]), ellipse([300.0, 300.0], [312.0, 256.0])]),
        ("blobs_small", vec![blobs(0x5eed, 300, 512.0, 512.0, 14.0)]),
        ("blobs_large", vec![blobs(0xbeef, 12, 512.0, 512.0, 180.0)]),
        ("wave_open", vec![open_wave(7)]),
    ]
}

fn transforms() -> Vec<(&'static str, Mat3)> {
    vec![
        ("id", Mat3::IDENTITY),
        ("frac", Mat3::translate(Vec2 { x: 0.37, y: -0.61 })),
        (
            "rs",
            Mat3::translate(Vec2 { x: 256.0, y: 256.0 })
                * Mat3::rotate_deg(17.0)
                * Mat3::scale(Vec2 { x: 1.7, y: 0.6 })
                * Mat3::translate(Vec2 { x: -256.0, y: -256.0 }),
        ),
        ("skew", Mat3::translate(Vec2 { x: 40.0, y: 10.0 }) * Mat3::skew_deg(25.0, 30.0) * Mat3::scale(Vec2 { x: 0.5, y: 0.5 })),
    ]
}

fn styles() -> Vec<(String, StrokeStyle)> {
    let mut out = Vec::new();
    let caps = [("butt", Cap::Butt), ("round", Cap::Round), ("square", Cap::Square)];
    let joins = [("miter", Join::Miter), ("roundj", Join::Round), ("bevel", Join::Bevel)];
    for (wn, w) in [("w1", 1.0), ("w6", 6.0), ("w24", 24.0)] {
        for (cn, c) in caps {
            for (jn, j) in joins {
                out.push((format!("{wn}-{cn}-{jn}"), StrokeStyle { width: w, cap: c, join: j, miter: 4.0, ..StrokeStyle::default() }));
            }
        }
    }
    let dashes: [(&str, Vec<f64>, f64); 3] =
        [("dash2", vec![12.0, 6.0], 0.0), ("dash3odd", vec![9.0, 4.0, 2.0], 3.5), ("dash4", vec![20.0, 5.0, 1.0, 5.0], 11.0)];
    for (dn, d, off) in dashes {
        out.push((format!("w6-{dn}"), StrokeStyle { width: 6.0, cap: Cap::Round, join: Join::Round, dash: Some((d, off)), ..StrokeStyle::default() }));
    }
    out.push(("w0".into(), StrokeStyle { width: 0.0, ..StrokeStyle::default() }));
    out.push(("w3-miter10".into(), StrokeStyle { width: 3.0, join: Join::Miter, miter: 10.0, ..StrokeStyle::default() }));
    out
}

fn mask_hash(data: &[f32]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for v in data {
        fnv(&mut h, &v.to_bits().to_le_bytes());
    }
    h
}

fn path_hash(p: &BezPath) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for el in p.elements() {
        let pts: Vec<kurbo::Point> = match *el {
            PathEl::MoveTo(a) => vec![a],
            PathEl::LineTo(a) => vec![a],
            PathEl::QuadTo(a, b) => vec![a, b],
            PathEl::CurveTo(a, b, c) => vec![a, b, c],
            PathEl::ClosePath => vec![],
        };
        fnv(&mut h, &[pts.len() as u8]);
        for q in pts {
            fnv(&mut h, &q.x.to_bits().to_le_bytes());
            fnv(&mut h, &q.y.to_bits().to_le_bytes());
        }
    }
    h
}

const W: u32 = 512;
const H: u32 = 512;

fn hash_mode() {
    let sh = shapes();
    let tr = transforms();
    for (sn, paths) in &sh {
        for (tn, m) in &tr {
            for (rn, rule) in [("nz", FillRule::NonZero), ("eo", FillRule::EvenOdd)] {
                let c = fill_coverage(paths, m, W, H, rule);
                println!("fill\t{sn}\t{tn}\t{rn}\t{:016x}", mask_hash(&c.data));
            }
        }
    }
    let st = styles();
    for (sn, paths) in &sh {
        for (stn, style) in &st {
            for res in [1.0, 2.5] {
                let o = stroke_outline(paths, style, res);
                let h = o.as_ref().map_or(0, path_hash);
                let n = o.as_ref().map_or(0, |p| p.elements().len());
                println!("outline\t{sn}\t{stn}\tres{res}\t{n}\t{h:016x}");
            }
            for (tn, m) in &tr {
                let c = stroke_coverage(paths, style, m, W, H);
                println!("stroke\t{sn}\t{stn}\t{tn}\t{:016x}", mask_hash(&c.data));
            }
        }
    }
}

fn time_mode(what: &str, secs: f64) {
    let sh = shapes();
    let tr = transforms();
    let st = styles();
    let frame = |sum: &mut f64| match what {
        "fill" => {
            for (_, paths) in &sh {
                for (_, m) in &tr {
                    let c = fill_coverage(paths, m, W, H, FillRule::NonZero);
                    *sum += c.data[(W * H / 2 + W / 2) as usize] as f64;
                }
            }
        }
        _ => {
            for (_, paths) in &sh {
                for (_, style) in st.iter().step_by(4) {
                    let c = stroke_coverage(paths, style, &tr[2].1, W, H);
                    *sum += c.data[(W * H / 2 + W / 2) as usize] as f64;
                }
            }
        }
    };
    let mut sum = 0.0;
    frame(&mut sum);
    let start = Instant::now();
    let mut best = f64::INFINITY;
    let mut n = 0u32;
    while start.elapsed().as_secs_f64() < secs || n < 3 {
        let t = Instant::now();
        frame(&mut sum);
        best = best.min(t.elapsed().as_secs_f64() * 1e3);
        n += 1;
    }
    println!("{what}\tmin_ms\t{best:.4}\tframes\t{n}\tsum\t{sum:.6}");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("time") => {
            let what = args.get(2).map_or("fill", String::as_str);
            let secs = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            time_mode(what, secs);
        }
        _ => hash_mode(),
    }
}

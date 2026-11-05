//! Offline sample preparer for mechanical-click.
//!
//! Cuts single-key events out of the donated recordings, level-matches them to
//! the synthesized pack and writes 16-bit mono 44.1 kHz `.wav` files that the
//! engine can decode directly. Kept dependency-free, like `gen_assets.rs`:
//!
//! ```text
//! rustc --edition 2024 -O tools/build_samples.rs -o tools/build_samples.exe
//! tools/build_samples.exe
//! ```
//!
//! Sources are *not* stored in the repository. Point the tool at a folder that
//! holds them; the emitted `.wav` files are what gets committed.

use std::f32::consts::TAU;
use std::fs;
use std::io::Write;
use std::path::Path;

const SR: f32 = 44_100.0;

/// One cut request, in milliseconds into the source file.
struct Cut {
    /// Pack stem, e.g. `keypunch`.
    file: &'static str,
    /// `press` or `up`.
    role: &'static str,
    start_ms: f32,
    end_ms: f32,
    /// Target peak as a fraction of full scale (1.0 = 0 dBFS).
    peak: f32,
    /// Rumble/DC corner in Hz.
    highpass: f32,
    /// Extra tilt applied after normalisation, dB.
    tilt_db: f32,
}

/// A finished pack: real press, plus a real key-up whenever the recording
/// contains one. `up` windows must be a *separate event*, not a shorter copy of
/// the press - otherwise the release just sounds like a quieter keystroke.
const CUTS: &[Cut] = &[
    // Mintty `keypunch.wav`: one keystroke - a sharp bright attack and a long
    // dense rattle, with no top-out event. Press only.
    Cut {
        file: "keypunch",
        role: "press",
        start_ms: 21.0,
        end_ms: 230.0,
        peak: 0.86,
        highpass: 70.0,
        tilt_db: 0.0,
    },
    // Mintty `keytyping4.wav`: click bottom-out, then a genuinely separate
    // top-out tick 85 ms later. Both halves are real.
    Cut {
        file: "keytyping-bright",
        role: "press",
        start_ms: 43.0,
        end_ms: 131.0,
        peak: 0.86,
        highpass: 80.0,
        tilt_db: 0.0,
    },
    Cut {
        file: "keytyping-bright",
        role: "up",
        start_ms: 133.0,
        end_ms: 225.0,
        peak: 0.50,
        highpass: 150.0,
        tilt_db: 0.0,
    },
    // Mintty `keytyping3.wav`: deep hollow bottom-out. The second event is the
    // stem/spring rattle inside the decay (a level minimum sits on either side
    // of it), which is the closest thing this take has to a release.
    Cut {
        file: "keytyping-deep",
        role: "press",
        start_ms: 44.0,
        end_ms: 250.0,
        peak: 0.80,
        highpass: 60.0,
        tilt_db: -1.0,
    },
    Cut {
        file: "keytyping-deep",
        role: "up",
        start_ms: 103.0,
        end_ms: 168.0,
        peak: 0.42,
        highpass: 140.0,
        tilt_db: 2.0,
    },
];

// ---------------------------------------------------------------------------
// WAV reading
// ---------------------------------------------------------------------------

fn u16_at(b: &[u8], i: usize) -> u32 {
    (b[i] as u32) | ((b[i + 1] as u32) << 8)
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    (b[i] as u32) | ((b[i + 1] as u32) << 8) | ((b[i + 2] as u32) << 16) | ((b[i + 3] as u32) << 24)
}

/// Decodes a PCM WAV into interleaved f32 in -1.0 ..= 1.0.
fn read_wav(path: &Path) -> (Vec<f32>, u32, usize) {
    let bytes = fs::read(path).expect("read source wav");
    assert!(
        bytes.len() > 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "{}: not a PCM wav",
        path.display()
    );

    let mut format = 0u32;
    let mut channels = 0u32;
    let mut rate = 0u32;
    let mut bits = 0u32;
    let mut data: &[u8] = &[];

    let mut i = 12;
    while i + 8 <= bytes.len() {
        let id = &bytes[i..i + 4];
        let size = u32_at(&bytes, i + 4) as usize;
        let body = &bytes[(i + 8).min(bytes.len())..(i + 8 + size).min(bytes.len())];
        match id {
            b"fmt " if body.len() >= 16 => {
                format = u16_at(body, 0);
                channels = u16_at(body, 2);
                rate = u32_at(body, 4);
                bits = u16_at(body, 14);
            }
            b"data" => data = body,
            _ => {}
        }
        // Chunks are word aligned.
        i += 8 + size + (size % 2);
    }
    assert_eq!(format, 1, "{}: only PCM sources are supported", path.display());
    assert!(
        channels > 0 && channels <= 8 && rate > 0,
        "{}: implausible fmt chunk (channels {channels}, rate {rate})",
        path.display()
    );
    assert!(
        matches!(bits, 8 | 16 | 24),
        "{}: unsupported {bits}-bit PCM source",
        path.display()
    );
    assert!(!data.is_empty(), "{}: empty data chunk", path.display());
    let channels = channels as usize;

    let mut out = Vec::with_capacity(data.len());
    match bits {
        8 => out.extend(data.iter().map(|&s| (s as f32 - 128.0) / 128.0)),
        16 => {
            let mut k = 0;
            while k + 2 <= data.len() {
                let v = (data[k] as i16) | ((data[k + 1] as i16) << 8);
                out.push(v as f32 / 32_768.0);
                k += 2;
            }
        }
        24 => {
            let mut k = 0;
            while k + 3 <= data.len() {
                let v = (data[k] as i32) | ((data[k + 1] as i32) << 8) | ((data[k + 2] as i32) << 16);
                let v = if v & 0x80_00_00 != 0 { v | !0x00_FF_FF_FF } else { v };
                out.push(v as f32 / 8_388_608.0);
                k += 3;
            }
        }
        _ => unreachable!("checked above"),
    }
    (out, rate, channels)
}

/// Stereo -> mono, then linear resample to [`SR`].
fn to_target(interleaved: Vec<f32>, rate: u32, channels: usize) -> Vec<f32> {
    let mono: Vec<f32> = if channels == 1 {
        interleaved
    } else {
        (0..interleaved.len() / channels)
            .map(|i| {
                let mut acc = 0.0f32;
                for c in 0..channels {
                    acc += interleaved[i * channels + c];
                }
                acc / channels as f32
            })
            .collect()
    };
    if (rate as f32) == SR {
        return mono;
    }
    let ratio = rate as f64 / SR as f64;
    let len = (mono.len() as f64 / ratio) as usize;
    (0..len)
        .map(|i| {
            let src = i as f64 * ratio;
            let a = src as usize;
            let frac = (src - a as f64) as f32;
            let x0 = mono[a.min(mono.len() - 1)];
            let x1 = mono[a.saturating_add(1).min(mono.len() - 1)];
            x0 + (x1 - x0) * frac
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Processing
// ---------------------------------------------------------------------------

/// One-pole highpass; removes the handling rumble these clips carry.
fn highpass(x: &[f32], hz: f32) -> Vec<f32> {
    let c = (-TAU * hz / SR).exp();
    let mut prev_x = 0.0f32;
    let mut prev_y = 0.0f32;
    x.iter()
        .map(|&s| {
            let y = s - prev_x + c * prev_y;
            prev_x = s;
            prev_y = y;
            y
        })
        .collect()
}

/// Weighted spectral tilt, applied as a one-pole lowpass blend so the tail of a
/// bottom-out stays warm instead of going thin.
fn tilt(x: &[f32], db: f32) -> Vec<f32> {
    if db.abs() < 0.01 {
        return x.to_vec();
    }
    // Positive dB -> brighter (less lowpass), negative -> deeper.
    const CORNER: f32 = 900.0;
    let c = (-TAU * CORNER / SR).exp();
    let mut low = 0.0f32;
    let k = (db / 12.0).clamp(-1.0, 1.0);
    x.iter()
        .map(|&s| {
            low = s * (1.0 - c) + low * c;
            s + (low - s) * -k
        })
        .collect()
}

fn render(cut: &Cut, source: &[f32]) -> Vec<f32> {
    let start = (cut.start_ms * SR / 1000.0) as usize;
    let end = ((cut.end_ms * SR / 1000.0) as usize).min(source.len());
    assert!(end > start + 16, "{} {}: empty window", cut.file, cut.role);
    let mut frames = highpass(&source[start..end], cut.highpass);
    frames = tilt(&frames, cut.tilt_db);

    let peak = frames.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    let gain = cut.peak / peak;
    let fade_in = (0.0003 * SR) as usize;
    let fade_out = (0.010 * SR) as usize;
    let total = frames.len();
    for (i, s) in frames.iter_mut().enumerate() {
        let mut v = *s * gain;
        if i < fade_in {
            v *= i as f32 / fade_in as f32;
        }
        if total - i < fade_out {
            v *= (total - i) as f32 / fade_out as f32;
        }
        *s = v.clamp(-0.98, 0.98);
    }
    frames
}

fn write_wav(path: &Path, samples: &[f32]) {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(SR as u32).to_le_bytes());
    out.extend_from_slice(&((SR as u32) * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes());
    }
    fs::File::create(path)
        .and_then(|mut f| f.write_all(&out))
        .expect("write wav");
}

fn db(v: f32) -> f32 {
    20.0 * (v.max(1e-9)).log10()
}

fn main() {
    let sources = std::env::args().nth(1).unwrap_or_else(|| ".".into());
    let out_dir = std::env::args()
        .nth(2)
        .unwrap_or_else(|| "assets/default_sounds".into());
    fs::create_dir_all(&out_dir).expect("output dir");

    let mut cache: Vec<(&'static str, Vec<f32>)> = Vec::new();
    let mut missing: Vec<&'static str> = Vec::new();

    for cut in CUTS {
        let stem = match cut.role {
            "press" => "press",
            _ => "up",
        };
        let name = match cut.file {
            "keypunch" => "src-keypunch.wav",
            "keytyping-bright" => "src-keytyping4.wav",
            _ => "src-keytyping3.wav",
        };
        let source: &Vec<f32> = if let Some((_, data)) = cache.iter().find(|(n, _)| *n == name) {
            data
        } else {
            let path = Path::new(&sources).join(name);
            if !path.exists() {
                if !missing.contains(&name) {
                    missing.push(name);
                }
                continue;
            }
            let (interleaved, rate, channels) = read_wav(&path);
            cache.push((name, to_target(interleaved, rate, channels)));
            &cache.iter().find(|(n, _)| *n == name).unwrap().1
        };

        let frames = render(cut, source);
        let peak = frames.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        let rms = (frames.iter().map(|s| s * s).sum::<f32>() / frames.len() as f32).sqrt();
        let target = Path::new(&out_dir).join(format!("{}-{}.wav", cut.file, stem));
        write_wav(&target, &frames);
        println!(
            "{:<26} {:<5} {:>5.1} ms  peak {:>6.1} dBFS  rms {:>6.1} dBFS",
            format!("{}-{}", cut.file, stem),
            cut.role,
            frames.len() as f32 * 1000.0 / SR,
            db(peak),
            db(rms)
        );
    }

    if !missing.is_empty() {
        println!(
            "skipped (sources not found in {sources}): {}",
            missing.join(", ")
        );
        println!("expected files: src-keypunch.wav, src-keytyping3.wav, src-keytyping4.wav");
        std::process::exit(1);
    }
}

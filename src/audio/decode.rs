//! Sample decoding: `.wav` (hound), `.ogg` (lewton) and `.flac` / `.mp3`
//! (symphonia) into mono `f32` buffers, trimmed and cached in RAM so playback
//! never touches the disk.

use std::io::Cursor;

use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

/// A decoded sample is never longer than this many frames, whatever the file
/// claims. 200 k frames is ~4.5 s at 44.1 kHz - far past the tail we keep, and
/// it stops a huge `data` chunk from being allocated in full.
const MAX_FRAMES: usize = 200_000;

/// Every extension the library accepts, shared by import, pack loading and zips.
pub const SUPPORTED_EXTS: [&str; 4] = ["wav", "ogg", "flac", "mp3"];

pub fn is_supported_ext(ext: &str) -> bool {
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    SUPPORTED_EXTS.contains(&ext.as_str())
}

/// A fully decoded, mono, disk-free sound ready for the mixer.
pub struct SoundBuffer {
    pub frames: Vec<f32>,
    pub rate: u32,
}

impl SoundBuffer {
    pub fn duration_ms(&self) -> f32 {
        self.frames.len() as f32 * 1000.0 / self.rate.max(1) as f32
    }
}

pub fn decode(bytes: &[u8], ext: &str) -> Result<SoundBuffer, String> {
    if bytes.len() < 12 {
        return Err("sample is empty".into());
    }
    let wav_magic = bytes.starts_with(b"RIFF");
    let ogg_magic = bytes.starts_with(b"OggS");
    let flac_magic = bytes.starts_with(b"fLaC");
    let mp3_magic = bytes.starts_with(b"ID3") || (bytes[0] == 0xFF && bytes[1] & 0xE0 == 0xE0);
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    let (frames, rate) = if wav_magic {
        decode_wav(bytes)?
    } else if ogg_magic {
        decode_ogg(bytes)?
    } else if flac_magic {
        decode_symphonia(bytes, "flac", symphonia::default::get_codecs())?
    } else if mp3_magic {
        decode_symphonia(bytes, "mp3", symphonia::default::get_codecs())?
    } else if ext == "wav" {
        decode_wav(bytes)?
    } else if ext == "ogg" {
        decode_ogg(bytes)?
    } else if ext == "flac" || ext == "mp3" {
        decode_symphonia(bytes, &ext, symphonia::default::get_codecs())?
    } else {
        return Err("unsupported audio format (use .wav, .ogg, .flac or .mp3)".into());
    };
    if frames.is_empty() {
        return Err("sample contains no audio".into());
    }
    Ok(finish(frames, rate))
}

/// Reads a user-picked sample from disk for import, enforcing the library's
/// 64 MB ceiling and decoding it once so an invalid file is rejected before it
/// is copied. Returns the bytes and the normalised extension.
pub fn read_import(path: &std::path::Path) -> Result<(Vec<u8>, String), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !is_supported_ext(&ext) {
        return Err("only .wav, .ogg, .flac and .mp3 samples can be imported".into());
    }
    let len = std::fs::metadata(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?
        .len();
    if len > crate::config::MAX_SAMPLE_BYTES {
        return Err(format!(
            "sample is too large ({} MB); the limit is 64 MB",
            len / (1024 * 1024)
        ));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    decode(&bytes, &ext)?;
    Ok((bytes, ext))
}

fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut reader =
        hound::WavReader::new(Cursor::new(bytes)).map_err(|e| format!("invalid wav: {e}"))?;
    let spec = reader.spec();
    let channels = spec.channels.max(1) as usize;
    let rate = spec.sample_rate.clamp(8_000, 384_000);
    // Per-channel budget, so the cap means the same thing at any channel count.
    let limit = MAX_FRAMES * channels;

    let interleaved: Vec<f32> = match (spec.sample_format, spec.bits_per_sample) {
        (hound::SampleFormat::Float, 32) => reader
            .samples::<f32>()
            .take(limit)
            .filter_map(|s| s.ok())
            .collect(),
        (hound::SampleFormat::Int, 8) => reader
            .samples::<i8>()
            .take(limit)
            .filter_map(|s| s.ok())
            .map(|s| s as f32 / 128.0)
            .collect(),
        (hound::SampleFormat::Int, 16) => reader
            .samples::<i16>()
            .take(limit)
            .filter_map(|s| s.ok())
            .map(|s| s as f32 / 32_768.0)
            .collect(),
        (hound::SampleFormat::Int, bits) if bits <= 32 => {
            let scale = 1.0 / (1i64 << (bits.min(32) - 1)) as f32;
            reader
                .samples::<i32>()
                .take(limit)
                .filter_map(|s| s.ok())
                .map(|s| s as f32 * scale)
                .collect()
        }
        _ => {
            return Err(format!(
                "unsupported wav encoding ({:?})",
                spec.sample_format
            ));
        }
    };
    Ok((downmix(interleaved, channels), rate))
}

fn decode_ogg(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    let mut reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(bytes))
        .map_err(|e| format!("invalid ogg: {e}"))?;
    let channels = (reader.ident_hdr.audio_channels as usize).max(1);
    let rate = reader.ident_hdr.audio_sample_rate.clamp(8_000, 384_000);
    let mut interleaved: Vec<f32> = Vec::new();
    loop {
        match reader.read_dec_packet_itl() {
            Ok(Some(packet)) => {
                interleaved.extend(packet.iter().map(|s| *s as f32 / 32_768.0));
                if interleaved.len() > MAX_FRAMES * channels {
                    // Nothing useful past this point; stop pathological files.
                    break;
                }
            }
            Ok(None) => break,
            Err(e) => return Err(format!("ogg decode failed: {e}")),
        }
    }
    Ok((downmix(interleaved, channels), rate))
}

fn decode_symphonia(
    bytes: &[u8],
    ext: &str,
    codecs: &CodecRegistry,
) -> Result<(Vec<f32>, u32), String> {
    let source = MediaSourceStream::new(
        Box::new(Cursor::new(bytes)),
        MediaSourceStreamOptions::default(),
    );
    let mut hint = Hint::new();
    hint.with_extension(ext);
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("invalid {ext}: {e}"))?;

    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| format!("{ext} has no audio track"))?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(params)) = &track.codec_params else {
        return Err(format!("{ext} has no audio codec parameters"));
    };
    let mut channels = params
        .channels
        .as_ref()
        .map(|c| c.count())
        .unwrap_or(1)
        .max(1);
    let mut rate = params.sample_rate.unwrap_or(44_100).clamp(8_000, 384_000);
    let mut decoder = codecs
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|e| format!("unsupported {ext} codec: {e}"))?;

    let mut interleaved: Vec<f32> = Vec::new();
    let mut scratch: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(SymError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(err) => return Err(format!("{ext} decode failed: {err}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymError::DecodeError(_)) => continue,
            Err(err) => return Err(format!("{ext} decode failed: {err}")),
        };
        let spec = decoded.spec();
        channels = spec.channels().count().max(1);
        rate = spec.rate().clamp(8_000, 384_000);
        let limit = MAX_FRAMES * channels;
        if interleaved.len() >= limit {
            break;
        }
        scratch.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut scratch);
        let take = scratch.len().min(limit - interleaved.len());
        interleaved.extend_from_slice(&scratch[..take]);
        if interleaved.len() >= limit {
            break;
        }
    }
    Ok((downmix(interleaved, channels), rate))
}

fn downmix(interleaved: Vec<f32>, channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved;
    }
    let mut out = Vec::with_capacity(interleaved.len() / channels);
    let mut acc = 0.0;
    let mut n = 0usize;
    for sample in interleaved {
        acc += sample;
        n += 1;
        if n == channels {
            out.push(acc / channels as f32);
            acc = 0.0;
            n = 0;
        }
    }
    out
}

/// Trims silence (that would otherwise be audible latency), caps the tail and
/// normalises the peak for the UI waveform.
fn finish(mut frames: Vec<f32>, rate: u32) -> SoundBuffer {
    let threshold = 0.0008; // ~ -62 dBFS
    let first = frames.iter().position(|s| s.abs() > threshold).unwrap_or(0);
    let last = frames
        .iter()
        .rposition(|s| s.abs() > threshold)
        .map(|i| i + 1)
        .unwrap_or(frames.len());
    if last > first {
        let pre_roll = (rate as usize / 4_000).min(first); // 0.25 ms of attack
        // Clamped so a pathological file can never produce an inverted range.
        let head = first.saturating_sub(pre_roll).min(last);
        frames.truncate(last);
        frames.drain(..head);
    }
    frames.truncate(rate as usize * 2);

    // Kill a click if the sample was cut mid-waveform.
    let fade = (rate as usize / 250).min(frames.len());
    let total = frames.len();
    for (i, s) in frames.iter_mut().enumerate().skip(total - fade) {
        let t = (total - i) as f32 / fade as f32;
        *s *= t;
    }

    SoundBuffer { frames, rate }
}

/// `n` normalised peak buckets for waveform previews.
pub fn peaks(buffer: &SoundBuffer, n: usize) -> Vec<f32> {
    if buffer.frames.is_empty() || n == 0 {
        return vec![0.0; n];
    }
    let mut out = Vec::with_capacity(n);
    let per = (buffer.frames.len() as f32 / n as f32).max(1.0);
    for i in 0..n {
        let start = (i as f32 * per) as usize;
        let end = (((i + 1) as f32 * per) as usize)
            .min(buffer.frames.len())
            .max(start + 1);
        let peak = buffer.frames[start..end]
            .iter()
            .fold(0.0f32, |m, s| m.max(s.abs()));
        out.push(peak);
    }
    let max = out.iter().fold(0.0f32, |m, s| m.max(*s)).max(1e-6);
    out.iter().map(|v| (v / max).clamp(0.0, 1.0)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minimal 16-bit mono WAV writer, just enough for the decoder under test.
    fn wav(rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_len = samples.len() * 2;
        let mut out = Vec::with_capacity(44 + data_len);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&(rate * 2).to_le_bytes());
        out.extend_from_slice(&2u16.to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data_len as u32).to_le_bytes());
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn decodes_and_trims_silence() {
        let mut samples = vec![0i16; 8_000];
        for (i, s) in samples[4_000..4_200].iter_mut().enumerate() {
            *s = ((i as f32 * 1.7).sin() * 6_000.0) as i16;
        }
        samples.extend(std::iter::repeat_n(0i16, 8_000));
        let buffer = decode(&wav(8_000, &samples), "wav").expect("decode");
        assert!(
            buffer.duration_ms() < 200.0,
            "silence was kept: {:?}",
            buffer.duration_ms()
        );
        // A couple of pre-roll frames are intentional (0.25 ms of attack); the
        // point is that the burst starts immediately, not after 500 ms.
        let head = (buffer.rate as usize / 100).min(buffer.frames.len());
        assert!(
            buffer.frames[..head].iter().any(|s| s.abs() > 0.01),
            "attack is not at the head of the sample"
        );
    }

    /// The two ceilings together: `take(MAX_FRAMES)` bounds the read, `finish`
    /// then keeps only the first 2 s. A file longer than both must come back as
    /// exactly the 2 s window rather than the whole payload.
    #[test]
    fn caps_absurd_frame_counts() {
        let rate = 44_100u32;
        let mut samples = vec![0i16; MAX_FRAMES + 1];
        for (i, s) in samples.iter_mut().enumerate() {
            *s = ((i as f32 * 0.01).sin() * 4_000.0) as i16;
        }
        let bytes = wav(rate, &samples);
        let buffer = decode(&bytes, "wav").expect("decode");
        assert_eq!(
            buffer.frames.len(),
            rate as usize * 2,
            "cap did not truncate a {}-sample file",
            samples.len()
        );
        assert!(buffer.frames.len() <= MAX_FRAMES);
    }

    /// A `data` chunk claiming more than the file holds must not panic; the
    /// decoder either stops at the real payload or reports the file as broken.
    #[test]
    fn survives_a_lied_about_data_size() {
        let rate = 44_100u32;
        let samples = vec![1_000i16; 8_000];
        let mut bytes = wav(rate, &samples);
        // Even, so hound's sample-size check still passes.
        bytes[40..44].copy_from_slice(&(u32::MAX - 1).to_le_bytes());
        if let Ok(buffer) = decode(&bytes, "wav") {
            assert!(buffer.frames.len() <= MAX_FRAMES);
        }
    }

    #[test]
    fn rejects_non_audio() {
        assert!(decode(b"not a wav file at all, but long enough", "wav").is_err());
        assert!(decode(b"tiny", "wav").is_err());
    }

    const FLAC_FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/pad-4s.flac");
    const MP3_FIXTURE: &[u8] = include_bytes!("../../tests/fixtures/tone-4s.mp3");

    #[test]
    fn decodes_flac_and_enforces_frame_and_duration_guards() {
        let codecs = symphonia::default::get_codecs();
        let (frames, rate) = decode_symphonia(FLAC_FIXTURE, "flac", codecs).expect("raw flac");
        assert_eq!(rate, 48_000);
        assert_eq!(frames.len(), MAX_FRAMES, "flac stream bypassed MAX_FRAMES");

        let buffer = decode(FLAC_FIXTURE, "flac").expect("decode flac");
        assert_eq!(buffer.rate, 48_000);
        assert_eq!(buffer.frames.len(), buffer.rate as usize * 2);
        assert!(buffer.frames.iter().any(|s| s.abs() > 0.1));
    }

    #[test]
    fn decodes_mp3_and_enforces_frame_and_duration_guards() {
        let codecs = symphonia::default::get_codecs();
        let (frames, rate) = decode_symphonia(MP3_FIXTURE, "mp3", codecs).expect("raw mp3");
        assert_eq!(rate, 48_000);
        assert_eq!(frames.len(), MAX_FRAMES, "mp3 stream bypassed MAX_FRAMES");

        let buffer = decode(MP3_FIXTURE, "mp3").expect("decode mp3");
        assert_eq!(buffer.rate, 48_000);
        assert_eq!(buffer.frames.len(), buffer.rate as usize * 2);
        let peak = buffer.frames.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.15, "decoded mp3 is nearly silent (peak {peak})");
    }

    #[test]
    fn sniffs_flac_and_mp3_by_content_not_just_extension() {
        assert!(decode(FLAC_FIXTURE, "bin").is_ok());
        assert!(decode(MP3_FIXTURE, "bin").is_ok());
    }

    #[test]
    fn import_accepts_all_formats_and_rejects_other_files() {
        let dir = std::env::temp_dir();
        let pid = std::process::id();
        let wav_path = dir.join(format!("mc-import-{pid}.wav"));
        std::fs::write(&wav_path, wav(8_000, &vec![1_000i16; 800])).expect("write wav");
        let flac_path = dir.join(format!("mc-import-{pid}.flac"));
        std::fs::write(&flac_path, FLAC_FIXTURE).expect("write flac");
        let mp3_path = dir.join(format!("mc-import-{pid}.mp3"));
        std::fs::write(&mp3_path, MP3_FIXTURE).expect("write mp3");

        for (path, expected) in [(&wav_path, "wav"), (&flac_path, "flac"), (&mp3_path, "mp3")] {
            let (bytes, ext) = read_import(path).expect("valid import");
            assert_eq!(ext, expected);
            assert!(!bytes.is_empty());
        }

        let bad = dir.join(format!("mc-import-{pid}.txt"));
        std::fs::write(&bad, b"not a sample").expect("write txt");
        assert!(read_import(&bad).is_err());
        assert!(read_import(&dir.join("mc-import-missing.wav")).is_err());

        // The 64 MB ceiling is checked from metadata before any bytes are read.
        let oversized = dir.join(format!("mc-import-{pid}-huge.flac"));
        let file = std::fs::File::create(&oversized).expect("create huge flac");
        file.set_len(crate::config::MAX_SAMPLE_BYTES + 1)
            .expect("grow huge flac");
        let err = read_import(&oversized).expect_err("oversized flac accepted");
        assert!(err.contains("too large"), "unexpected error: {err}");

        for path in [wav_path, flac_path, mp3_path, bad, oversized] {
            let _ = std::fs::remove_file(path);
        }
    }
}

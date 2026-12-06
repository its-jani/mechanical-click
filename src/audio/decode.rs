//! Sample decoding: `.wav` (hound) and `.ogg` (lewton) into mono `f32` buffers,
//! trimmed and cached in RAM so playback never touches the disk.

use std::io::Cursor;

/// A decoded sample is never longer than this many frames, whatever the file
/// claims. 200 k frames is ~4.5 s at 44.1 kHz - far past the tail we keep, and
/// it stops a huge `data` chunk from being allocated in full.
const MAX_FRAMES: usize = 200_000;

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
    let ogg_magic = &bytes[0..4] == b"OggS";
    let wav_magic = &bytes[0..4] == b"RIFF";
    let (frames, rate) = if wav_magic {
        decode_wav(bytes)?
    } else if ogg_magic || ext.eq_ignore_ascii_case("ogg") {
        decode_ogg(bytes)?
    } else {
        return Err("unsupported audio format (use .wav or .ogg)".into());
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
    if ext != "wav" && ext != "ogg" {
        return Err("only .wav and .ogg samples can be imported".into());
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
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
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

    #[test]
    fn import_accepts_wav_and_rejects_other_files() {
        let dir = std::env::temp_dir();
        let good = dir.join(format!("mc-import-{}.wav", std::process::id()));
        std::fs::write(&good, wav(8_000, &vec![1_000i16; 800])).expect("write wav");
        let (bytes, ext) = read_import(&good).expect("valid wav import");
        assert_eq!(ext, "wav");
        assert!(!bytes.is_empty());

        let bad = dir.join(format!("mc-import-{}.txt", std::process::id()));
        std::fs::write(&bad, b"not a sample").expect("write txt");
        assert!(read_import(&bad).is_err());
        assert!(read_import(&dir.join("mc-import-missing.wav")).is_err());

        let _ = std::fs::remove_file(good);
        let _ = std::fs::remove_file(bad);
    }
}

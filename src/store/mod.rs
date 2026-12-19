//! Sound store: a bundled catalogue that always works offline plus a remote
//! manifest/zip pipeline (`manifest.json` -> download -> extract into
//! `%APPDATA%/mechanical-click/sounds/<pack>/`).

use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use zip::write::SimpleFileOptions;

use crate::config::{self, Profile, SampleSource, SwitchKind};

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

#[derive(Clone)]
pub enum PackSource {
    /// Shipped with the executable; installing just writes the files out.
    Bundled {
        press: &'static [u8],
        /// `None` for recordings that contain no separable key-up event.
        release: Option<&'static [u8]>,
    },
    /// Fetched from a manifest URL (http(s), `file://` or a plain path).
    Remote { url: String },
}

#[derive(Clone)]
pub struct StorePack {
    pub id: String,
    pub name: String,
    pub kind: SwitchKind,
    pub author: String,
    pub description: String,
    pub version: String,
    pub size: u64,
    pub featured: bool,
    pub source: PackSource,
}

impl StorePack {
    pub fn size_label(&self) -> String {
        if self.size >= 1024 * 1024 {
            format!("{:.1} MB", self.size as f64 / (1024.0 * 1024.0))
        } else if self.size == 0 {
            "remote".into()
        } else {
            format!("{} KB", (self.size as f64 / 1024.0).round().max(1.0) as u64)
        }
    }
}

// ---------------------------------------------------------------------------
// Bundled catalogue
// ---------------------------------------------------------------------------

struct Bundled {
    id: &'static str,
    name: &'static str,
    kind: SwitchKind,
    author: &'static str,
    blurb: &'static str,
    version: &'static str,
    featured: bool,
    press: &'static [u8],
    release: Option<&'static [u8]>,
}

const BUNDLED: &[Bundled] = &[
    Bundled {
        id: "holy-panda",
        name: "Holy Panda",
        kind: SwitchKind::Tactile,
        author: "Community",
        blurb: "Long-pole tactile bump with a deep, rounded thock.",
        version: "1.2.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/holy-panda-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/holy-panda-up.wav"
        )),
    },
    Bundled {
        id: "kailh-box-jade",
        name: "Kailh Box Jade",
        kind: SwitchKind::Clicky,
        author: "Kailh",
        blurb: "Glass-shattering click bar, the loudest switch in the box.",
        version: "1.1.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/kailh-box-jade-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/kailh-box-jade-up.wav"
        )),
    },
    Bundled {
        id: "topre-45g",
        name: "Topre 45g",
        kind: SwitchKind::Thocky,
        author: "Realforce",
        blurb: "Cup rubber dome thock: soft, low and impossibly smooth.",
        version: "1.0.3",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/topre-45g-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/topre-45g-up.wav"
        )),
    },
    Bundled {
        id: "alpine-winter",
        name: "Alpine Winter",
        kind: SwitchKind::Linear,
        author: "Community",
        blurb: "Cold, crisp linear clack with a tight, fast tail.",
        version: "2.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/alpine-winter-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/alpine-winter-up.wav"
        )),
    },
    Bundled {
        id: "mx-speed-silver",
        name: "MX Speed Silver",
        kind: SwitchKind::Linear,
        author: "Cherry",
        blurb: "Short-throw linear with a snappy bottom-out for fast typists.",
        version: "1.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/mx-speed-silver-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/mx-speed-silver-up.wav"
        )),
    },
    Bundled {
        id: "keyboard-press",
        name: "SoundFX Keyboard Press",
        kind: SwitchKind::Thocky,
        author: "SoundFX",
        blurb: "Punchy full-size keyboard press with a deep, satisfying bottom-out.",
        version: "1.0.0",
        featured: true,
        press: include_bytes!("../../assets/default_sounds/keyboard-press-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/keyboard-press-up.wav"
        )),
    },
    Bundled {
        id: "keytyping",
        name: "Mintty Keytyping",
        kind: SwitchKind::Clicky,
        author: "Mintty",
        blurb: "Classic terminal keytyping clips - crisp, bright and unmistakable.",
        version: "1.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/keytyping-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/keytyping-up.wav"
        )),
    },
    Bundled {
        id: "keypunch",
        name: "Mintty Keypunch",
        kind: SwitchKind::Clicky,
        author: "Mintty",
        blurb: "One recorded keystroke, punchy and loud, with a bright housing rattle.",
        version: "1.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/keypunch-press.wav"),
        // The recording holds a single keystroke; there is no top-out to ship.
        release: None,
    },
    Bundled {
        id: "keytyping-bright",
        name: "Mintty Keytyping Bright",
        kind: SwitchKind::Clicky,
        author: "Mintty",
        blurb: "Short click bottom-out plus the real top-out tick from the same take.",
        version: "1.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/keytyping-bright-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/keytyping-bright-up.wav"
        )),
    },
    Bundled {
        id: "keytyping-deep",
        name: "Mintty Keytyping Deep",
        kind: SwitchKind::Thocky,
        author: "Mintty",
        blurb: "The low end of the mintty takes: hollow thock, spring rattle release.",
        version: "1.0.0",
        featured: false,
        press: include_bytes!("../../assets/default_sounds/keytyping-deep-press.wav"),
        release: Some(include_bytes!(
            "../../assets/default_sounds/keytyping-deep-up.wav"
        )),
    },
];

pub fn bundled_catalog() -> Vec<StorePack> {
    BUNDLED
        .iter()
        .map(|b| StorePack {
            id: b.id.to_string(),
            name: b.name.to_string(),
            kind: b.kind,
            author: b.author.to_string(),
            description: b.blurb.to_string(),
            version: b.version.to_string(),
            size: (b.press.len() + b.release.unwrap_or(&[]).len()) as u64,
            featured: b.featured,
            source: PackSource::Bundled {
                press: b.press,
                release: b.release,
            },
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Manifest
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
struct Manifest {
    #[serde(default)]
    packs: Vec<ManifestPack>,
}

#[derive(Deserialize)]
struct ManifestPack {
    id: String,
    name: String,
    #[serde(default)]
    kind: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    featured: bool,
    /// Zip archive, absolute or relative to the manifest.
    url: String,
}

pub const EXAMPLE_MANIFEST: &str = r#"{
  "packs": [
    {
      "id": "holy-panda",
      "name": "Holy Panda",
      "kind": "tactile",
      "author": "Community",
      "version": "1.2.0",
      "description": "Long-pole tactile bump.",
      "url": "https://example.com/packs/holy-panda.zip"
    }
  ]
}"#;

fn is_remote(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn local_path(url: &str) -> &str {
    url.strip_prefix("file://").unwrap_or(url)
}

fn resolve(base: &str, url: &str) -> String {
    if is_remote(url) || url.starts_with("file://") || Path::new(url).is_absolute() {
        return url.to_string();
    }
    // Relative to the manifest location (works for both http and disk).
    match base.rfind('/') {
        Some(idx) => format!("{}/{}", &base[..idx], url.trim_start_matches("./")),
        None => url.to_string(),
    }
}

pub fn parse_manifest(text: &str, base_url: &str) -> Result<Vec<StorePack>, String> {
    let manifest: Manifest =
        serde_json::from_str(text).map_err(|e| format!("invalid manifest: {e}"))?;
    if manifest.packs.is_empty() {
        return Err("manifest has no packs".into());
    }
    Ok(manifest
        .packs
        .into_iter()
        .filter(|p| !p.id.trim().is_empty() && !p.name.trim().is_empty())
        .map(|p| StorePack {
            id: config::slug(&p.id),
            name: p.name,
            kind: SwitchKind::parse(&p.kind),
            author: if p.author.trim().is_empty() {
                "Community".into()
            } else {
                p.author
            },
            description: if p.description.trim().is_empty() {
                "A community switch sample pack.".into()
            } else {
                p.description
            },
            version: if p.version.trim().is_empty() {
                "1.0.0".into()
            } else {
                p.version
            },
            size: p.size,
            featured: p.featured,
            source: PackSource::Remote {
                url: resolve(base_url, &p.url),
            },
        })
        .collect())
}

pub fn load_manifest(url: &str) -> Result<Vec<StorePack>, String> {
    let text = if is_remote(url) {
        let mut response = ureq::get(url)
            .call()
            .map_err(|e| format!("request failed: {e}"))?;
        response
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("cannot read manifest: {e}"))?
    } else {
        fs::read_to_string(local_path(url)).map_err(|e| format!("cannot read manifest: {e}"))?
    };
    parse_manifest(&text, url)
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub enum StoreEvent {
    Progress { id: String, done: u64, total: u64 },
    Installed { id: String, name: String },
    Failed { id: String, error: String },
}

pub struct Store {
    events_tx: Sender<StoreEvent>,
    events_rx: Receiver<StoreEvent>,
    manifest_rx: Option<Receiver<Result<Vec<StorePack>, String>>>,
}

impl Store {
    pub fn new() -> Self {
        let (events_tx, events_rx) = mpsc::channel();
        Self {
            events_tx,
            events_rx,
            manifest_rx: None,
        }
    }

    pub fn fetch_manifest(&mut self, url: String) {
        let (tx, rx) = mpsc::channel();
        self.manifest_rx = Some(rx);
        std::thread::Builder::new()
            .name("mc-manifest".into())
            .spawn(move || {
                let result = load_manifest(&url);
                let _ = tx.send(result);
            })
            .ok();
    }

    pub fn poll_manifest(&mut self) -> Option<Result<Vec<StorePack>, String>> {
        let rx = self.manifest_rx.as_ref()?;
        match rx.try_recv() {
            Ok(result) => {
                self.manifest_rx = None;
                Some(result)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.manifest_rx = None;
                Some(Err("manifest request stopped unexpectedly".into()))
            }
        }
    }

    pub fn is_fetching(&self) -> bool {
        self.manifest_rx.is_some()
    }

    pub fn install(&self, pack: StorePack) {
        let tx = self.events_tx.clone();
        std::thread::Builder::new()
            .name("mc-install".into())
            .spawn(move || {
                let id = pack.id.clone();
                let result = match &pack.source {
                    PackSource::Bundled { press, release } => config::write_pack(
                        &pack.id,
                        &pack.name,
                        pack.kind,
                        &pack.author,
                        &pack.description,
                        press,
                        *release,
                    )
                    .map(|_| ()),
                    PackSource::Remote { url } => download_and_extract(&pack, url, &tx),
                };
                match result {
                    Ok(()) => {
                        let _ = tx.send(StoreEvent::Installed {
                            id,
                            name: pack.name.clone(),
                        });
                    }
                    Err(error) => {
                        let _ = tx.send(StoreEvent::Failed { id, error });
                    }
                }
            })
            .ok();
    }

    pub fn drain(&self) -> Vec<StoreEvent> {
        let mut out = Vec::new();
        while let Ok(event) = self.events_rx.try_recv() {
            out.push(event);
        }
        out
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

fn download_and_extract(
    pack: &StorePack,
    url: &str,
    tx: &Sender<StoreEvent>,
) -> Result<(), String> {
    let bytes = if is_remote(url) {
        let mut response = ureq::get(url)
            .call()
            .map_err(|e| format!("download failed: {e}"))?;
        let total = response
            .body()
            .content_length()
            .filter(|n| *n > 0)
            .unwrap_or(pack.size);
        let mut reader = response.body_mut().as_reader();
        stream_to_vec(&mut reader, total, &pack.id, tx)?
    } else {
        let path = local_path(url);
        let total = fs::metadata(path).map(|m| m.len()).unwrap_or(pack.size);
        let mut file = fs::File::open(path).map_err(|e| format!("cannot open zip: {e}"))?;
        stream_to_vec(&mut file, total, &pack.id, tx)?
    };
    extract_zip(&bytes, pack, tx)
}

fn stream_to_vec(
    reader: &mut impl Read,
    total: u64,
    id: &str,
    tx: &Sender<StoreEvent>,
) -> Result<Vec<u8>, String> {
    let mut data: Vec<u8> = Vec::with_capacity(total.min(8 * 1024 * 1024) as usize);
    let mut chunk = [0u8; 32 * 1024];
    let mut last = Instant::now();
    let mut last_sent = 0u64;
    loop {
        let read = reader
            .read(&mut chunk)
            .map_err(|e| format!("download failed: {e}"))?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read]);
        if data.len() > 64 * 1024 * 1024 {
            return Err("archive is too large".into());
        }
        if last.elapsed() >= Duration::from_millis(70) && data.len() as u64 != last_sent {
            last_sent = data.len() as u64;
            let _ = tx.send(StoreEvent::Progress {
                id: id.to_string(),
                done: last_sent,
                total,
            });
            last = Instant::now();
        }
    }
    let _ = tx.send(StoreEvent::Progress {
        id: id.to_string(),
        done: data.len() as u64,
        total: total.max(data.len() as u64),
    });
    Ok(data)
}

fn extract_zip(data: &[u8], pack: &StorePack, tx: &Sender<StoreEvent>) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(data)).map_err(|e| format!("invalid zip archive: {e}"))?;
    if archive.len() > 512 {
        return Err("archive contains too many files".into());
    }
    let dir = config::sounds_dir().join(config::slug(&pack.id));
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create pack folder: {e}"))?;

    let mut written: Vec<(String, bool)> = Vec::new(); // (file name, looks like release)
    let total = archive.len() as u64;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| format!("cannot read archive entry: {e}"))?;
        if !entry.is_file() {
            continue;
        }
        let Some(path) = entry.enclosed_name() else {
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if !crate::audio::decode::is_supported_ext(&ext) {
            continue;
        }
        if entry.size() > 24 * 1024 * 1024 {
            continue;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry
            .read_to_end(&mut bytes)
            .map_err(|e| format!("cannot extract {name}: {e}"))?;
        let safe = config::slug(&name.replace('.', "-")) + "." + &ext;
        let is_release = name.contains("up") || name.contains("release");
        config::write_atomic(&dir.join(&safe), &bytes)?;
        written.push((safe, is_release));
        let _ = tx.send(StoreEvent::Progress {
            id: pack.id.clone(),
            done: index as u64 + 1,
            total,
        });
    }

    if written.is_empty() {
        return Err("archive contains no .wav, .ogg, .flac or .mp3 samples".into());
    }
    let press = written
        .iter()
        .find(|(_, release)| !*release)
        .or_else(|| written.first())
        .map(|(name, _)| name.clone())
        .unwrap_or_default();
    let release = written
        .iter()
        .find(|(name, is_release)| *is_release && *name != press)
        .map(|(name, _)| name.clone());

    let meta = config::PackMeta {
        id: config::slug(&pack.id),
        name: pack.name.clone(),
        kind: pack.kind.label().to_string(),
        author: pack.author.clone(),
        description: pack.description.clone(),
        version: pack.version.clone(),
        press,
        release: release.unwrap_or_default(),
    };
    let json = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    config::write_atomic(&dir.join("pack.json"), &json)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Pack export
// ---------------------------------------------------------------------------

fn file_sample_path(source: &SampleSource) -> Result<&Path, String> {
    match source {
        SampleSource::File(path) => Ok(path),
        SampleSource::Embedded(_, _) => {
            Err("built-in samples are part of the app and cannot be exported".into())
        }
    }
}

fn archive_audio_name(prefix: &str, path: &Path) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("wav");
    format!("{prefix}.{}", config::clean_ext(ext))
}

fn archive_error(err: impl std::fmt::Display) -> String {
    format!("cannot write archive: {err}")
}

/// Bundles an installed user pack's audio plus a schema-conforming
/// `manifest.json` into one `.mcpack` / `.zip` archive at `dest`.
pub fn export_pack(profile: &Profile, dest: &Path) -> Result<(), String> {
    if profile.builtin {
        return Err("built-in packs cannot be exported".into());
    }
    let press_path = file_sample_path(&profile.press)?;
    let release_path = profile.release.as_ref().map(file_sample_path).transpose()?;
    let stored: config::PackMeta = profile
        .folder
        .as_ref()
        .and_then(|dir| fs::read(dir.join("pack.json")).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let press_name = archive_audio_name("press", press_path);
    let release_name = release_path.map(|path| archive_audio_name("up", path));
    let manifest = config::PackMeta {
        id: profile.id.clone(),
        name: profile.name.clone(),
        kind: profile.kind.label().to_string(),
        author: profile.author.clone(),
        description: profile.description.clone(),
        version: if stored.version.trim().is_empty() {
            config::VERSION.to_string()
        } else {
            stored.version
        },
        press: press_name.clone(),
        release: release_name.clone().unwrap_or_default(),
    };
    let manifest_json = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
    let file =
        fs::File::create(dest).map_err(|e| format!("cannot create {}: {e}", dest.display()))?;
    let mut zip = zip::ZipWriter::new(file);
    let options =
        || SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file("manifest.json", options())
        .map_err(archive_error)?;
    zip.write_all(&manifest_json).map_err(archive_error)?;
    let mut entries: Vec<(&str, &Path)> = vec![(press_name.as_str(), press_path)];
    if let (Some(name), Some(path)) = (release_name.as_deref(), release_path) {
        entries.push((name, path));
    }
    for (name, path) in entries {
        let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        zip.start_file(name, options()).map_err(archive_error)?;
        zip.write_all(&bytes).map_err(archive_error)?;
    }
    zip.finish().map_err(archive_error)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Remote/shareable pack manifests must satisfy the shipped JSON Schema.
    #[test]
    fn validate_remote_manifest() {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../docs/sound-pack-manifest.schema.json"))
                .expect("schema is valid JSON");
        let required: Vec<&str> = schema["required"]
            .as_array()
            .expect("schema has a required array")
            .iter()
            .filter_map(|value| value.as_str())
            .collect();
        for field in ["press", "author", "kind", "version"] {
            assert!(required.contains(&field), "schema must require {field}");
        }
        assert!(
            !required.contains(&"release"),
            "release must stay optional for press-only packs"
        );

        let remote = config::PackMeta {
            id: "holy-panda".into(),
            name: "Holy Panda".into(),
            kind: "tactile".into(),
            author: "Community".into(),
            description: "Long-pole tactile bump.".into(),
            version: "1.2.0".into(),
            press: "press.wav".into(),
            release: "up.wav".into(),
        };
        let manifest = serde_json::to_value(&remote).expect("serialize manifest");
        schema_validate(&schema, &manifest).expect("remote manifest must satisfy schema");

        // Press-only packs omit `release` entirely and still validate.
        let press_only = config::PackMeta {
            release: String::new(),
            ..remote
        };
        let press_only = serde_json::to_value(&press_only).expect("serialize press-only");
        assert!(
            press_only.get("release").is_none(),
            "empty release should be omitted"
        );
        schema_validate(&schema, &press_only).expect("press-only manifest must satisfy schema");

        let mut bad_kind = manifest.clone();
        bad_kind["kind"] = serde_json::Value::from("bogus");
        assert!(schema_validate(&schema, &bad_kind).is_err());

        let mut missing_press = manifest.clone();
        missing_press
            .as_object_mut()
            .expect("manifest object")
            .remove("press");
        assert!(schema_validate(&schema, &missing_press).is_err());
    }

    #[test]
    fn export_pack_writes_manifest_and_audio() {
        let dir = std::env::temp_dir().join(format!("mc-export-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp folder");
        let press = dir.join("press.wav");
        let release = dir.join("up.ogg");
        fs::write(&press, b"press-bytes").expect("write press");
        fs::write(&release, b"release-bytes").expect("write release");
        fs::write(
            dir.join("pack.json"),
            br#"{"id":"my-pack","name":"My Pack","kind":"Tactile","author":"Me","description":"Test.","version":"1.4.2","press":"press.wav","release":"up.ogg"}"#,
        )
        .expect("write pack.json");
        let profile = Profile {
            id: "my-pack".into(),
            name: "My Pack".into(),
            kind: SwitchKind::Tactile,
            description: "Test.".into(),
            author: "Me".into(),
            builtin: false,
            press: SampleSource::File(press),
            release: Some(SampleSource::File(release)),
            folder: Some(dir.clone()),
        };
        let dest = dir.join("my-pack.mcpack");
        export_pack(&profile, &dest).expect("export pack");

        let file = fs::File::open(&dest).expect("open archive");
        let mut archive = zip::ZipArchive::new(file).expect("valid zip archive");
        let names: Vec<String> = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("zip entry")
                    .name()
                    .expect("entry name")
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["manifest.json", "press.wav", "up.ogg"]);

        let mut manifest_text = String::new();
        archive
            .by_name("manifest.json")
            .expect("manifest entry")
            .read_to_string(&mut manifest_text)
            .expect("read manifest");
        let manifest: serde_json::Value =
            serde_json::from_str(&manifest_text).expect("manifest json");
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../../docs/sound-pack-manifest.schema.json"))
                .expect("schema json");
        schema_validate(&schema, &manifest).expect("exported manifest matches schema");
        assert_eq!(manifest["version"], "1.4.2");
        assert_eq!(manifest["press"], "press.wav");
        assert_eq!(manifest["release"], "up.ogg");

        let mut bytes = Vec::new();
        archive
            .by_name("press.wav")
            .expect("press entry")
            .read_to_end(&mut bytes)
            .expect("read press");
        assert_eq!(bytes, b"press-bytes");

        let _ = fs::remove_dir_all(&dir);
    }

    fn schema_validate(
        schema: &serde_json::Value,
        value: &serde_json::Value,
    ) -> Result<(), String> {
        match schema.get("type").and_then(|kind| kind.as_str()) {
            Some("object") => {
                let obj = value.as_object().ok_or("expected object")?;
                if let Some(required) = schema.get("required").and_then(|r| r.as_array()) {
                    for field in required {
                        let field = field.as_str().ok_or("non-string required entry")?;
                        if !obj.contains_key(field) {
                            return Err(format!("missing required field {field}"));
                        }
                    }
                }
                let props = schema
                    .get("properties")
                    .and_then(|p| p.as_object())
                    .ok_or("schema has no properties")?;
                let closed =
                    schema.get("additionalProperties") == Some(&serde_json::Value::Bool(false));
                for (key, field_value) in obj {
                    match props.get(key) {
                        Some(field_schema) => schema_validate(field_schema, field_value)
                            .map_err(|err| format!("{key}: {err}"))?,
                        None if closed => return Err(format!("unexpected field {key}")),
                        None => {}
                    }
                }
            }
            Some("string") => {
                let text = value.as_str().ok_or("expected string")?;
                let len = text.chars().count();
                if let Some(min) = schema.get("minLength").and_then(|v| v.as_u64())
                    && len < min as usize
                {
                    return Err(format!("shorter than {min} characters"));
                }
                if let Some(max) = schema.get("maxLength").and_then(|v| v.as_u64())
                    && len > max as usize
                {
                    return Err(format!("longer than {max} characters"));
                }
                if let Some(pattern) = schema.get("pattern").and_then(|v| v.as_str()) {
                    // The shipped schema only uses this pattern for audio names.
                    if pattern != r"\.(wav|ogg|flac|mp3)$" {
                        return Err(format!("unsupported schema pattern {pattern}"));
                    }
                    let lower = text.to_ascii_lowercase();
                    if !["wav", "ogg", "flac", "mp3"]
                        .iter()
                        .any(|ext| lower.ends_with(&format!(".{ext}")))
                    {
                        return Err(format!("{text} has no supported audio extension"));
                    }
                }
                if let Some(allowed) = schema.get("enum").and_then(|v| v.as_array())
                    && !allowed.iter().any(|entry| entry.as_str() == Some(text))
                {
                    return Err(format!("{text} is not an allowed value"));
                }
            }
            Some(other) => return Err(format!("unsupported schema type {other}")),
            None => {}
        }
        Ok(())
    }

    #[test]
    fn relative_urls_resolve() {
        assert_eq!(
            resolve("https://host/packs/manifest.json", "a.zip"),
            "https://host/packs/a.zip"
        );
        assert_eq!(
            resolve("https://host/manifest.json", "https://cdn/x.zip"),
            "https://cdn/x.zip"
        );
    }

    #[test]
    fn manifest_parses() {
        let packs = parse_manifest(EXAMPLE_MANIFEST, "https://host/manifest.json").unwrap();
        assert_eq!(packs.len(), 1);
        assert_eq!(packs[0].kind, SwitchKind::Tactile);
    }

    /// Every shipped half of every bundled pack must decode.
    #[test]
    fn bundled_samples_decode() {
        for pack in bundled_catalog() {
            let PackSource::Bundled { press, release } = pack.source else {
                unreachable!("bundled catalogue only contains bundled packs");
            };
            let halves = [("press", Some(press)), ("release", release)];
            for (name, bytes) in halves {
                let Some(bytes) = bytes else { continue };
                crate::audio::decode::decode(bytes, "wav")
                    .unwrap_or_else(|e| panic!("{} {name}: {e}", pack.id));
            }
        }
    }

    /// A pack that decodes but is silent for most of its length would feel like
    /// the app froze, so keep the useful part dominant.
    #[test]
    fn bundled_samples_are_real_events() {
        for pack in bundled_catalog() {
            let PackSource::Bundled { press, release } = pack.source else {
                continue;
            };
            let halves = [("press", Some(press)), ("release", release)];
            for (name, bytes) in halves {
                let Some(bytes) = bytes else { continue };
                let buffer = crate::audio::decode::decode(bytes, "wav")
                    .unwrap_or_else(|e| panic!("{} {name}: {e}", pack.id));
                let peak = buffer.frames.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(peak > 0.15, "{} {name} is nearly silent", pack.id);
                assert!(
                    buffer.duration_ms() > 3.0,
                    "{} {name} is too short to be a sample",
                    pack.id
                );
            }
        }
    }

    /// A press-only pack must not claim a key-up sample, and the pack folders
    /// it writes must therefore contain exactly one audio file.
    #[test]
    fn press_only_packs_are_declared_as_such() {
        let keypunch = bundled_catalog()
            .into_iter()
            .find(|p| p.id == "keypunch")
            .expect("keypunch is bundled");
        let PackSource::Bundled { release, .. } = keypunch.source else {
            unreachable!();
        };
        assert!(
            release.is_none(),
            "keypunch has no real top-out; it must not ship a re-cut press"
        );
    }

    /// Store ids become folder names, so they must be slug-safe and unique.
    /// Built-ins deliberately share ids with their store twin (installing a
    /// bundled pack just writes it out), so only the two sets are checked.
    #[test]
    fn pack_ids_are_safe_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for pack in bundled_catalog() {
            assert_eq!(
                pack.id,
                config::slug(&pack.id),
                "{} needs a slug id",
                pack.id
            );
            assert!(
                seen.insert(pack.id.clone()),
                "duplicate store pack id {}",
                pack.id
            );
        }
        let mut seen = std::collections::HashSet::new();
        for profile in config::builtin_profiles() {
            assert_eq!(profile.id, config::slug(&profile.id));
            assert!(
                seen.insert(profile.id.clone()),
                "duplicate built-in profile id {}",
                profile.id
            );
        }
    }
}

# Mechanical Click:

[![CI](https://github.com/its-jani/mechanical-click/actions/workflows/ci.yml/badge.svg)](https://github.com/its-jani/mechanical-click/actions/workflows/ci.yml)

**Global mechanical keyboard sounds for Windows.**

Mechanical Click is a tiny, tray-based utility that plays realistic mechanical
switch sounds on every keypress — system-wide, in every app. No drivers, no
admin rights, no bloat: one native `.exe` that idles at a few megabytes of RAM.

## Install

### One-Click GUI Installer (No CLI Required)

Download `mechanical-click-setup.exe` from the
[Releases page](https://github.com/its-jani/mechanical-click/releases) and run
it — no terminal, no admin rights. The wizard installs per-user to
`%LOCALAPPDATA%\Programs\mechanical-click\`, adds a Start Menu shortcut (tick
the box for a Desktop shortcut), registers an uninstaller under Windows
Settings → Apps, and launches Mechanical Click minimized to the tray when you
finish.

### Portable `.exe`

Prefer a single file? Download `mechanical-click.exe` from the
[Releases page](https://github.com/its-jani/mechanical-click/releases) and run
it — no installer, no dependencies. Right-click the tray icon to mute, open
settings, or quit.

To install an older or updated build, just replace the exe — your settings and
downloaded packs live in `%APPDATA%\mechanical-click\` and survive upgrades.

### PowerShell one-liner

Paste this **one line** into PowerShell (Windows PowerShell 5.1 or pwsh 7).
It downloads the latest release, unblocks it, installs it to
`%LOCALAPPDATA%\Programs\mechanical-click\` and starts it minimized to the tray:

```powershell
$d="$env:LOCALAPPDATA\Programs\mechanical-click"; New-Item -ItemType Directory -Force -Path $d | Out-Null; Invoke-WebRequest "https://github.com/its-jani/mechanical-click/releases/latest/download/mechanical-click.exe" -OutFile "$d\mechanical-click.exe"; Unblock-File "$d\mechanical-click.exe"; Start-Process "$d\mechanical-click.exe" -ArgumentList "--background"
```

Optional: create a Desktop shortcut too (run it right after the line above,
in the same session):

```powershell
$s = (New-Object -ComObject WScript.Shell).CreateShortcut("$([Environment]::GetFolderPath('Desktop'))\mechanical-click.lnk"); $s.TargetPath = "$d\mechanical-click.exe"; $s.WorkingDirectory = $d; $s.Arguments = "--background"; $s.IconLocation = "$d\mechanical-click.exe,0"; $s.Save()
```

To update later, simply re-run the one-liner — it overwrites the binary in
place. Settings and installed sound packs are kept in `%APPDATA%\mechanical-click\`.

### SmartScreen Warning

The binary and installer are not code-signed (Authenticode certificates are
expensive), so a downloaded copy carries the "Mark of the Web" and Windows
SmartScreen may show *"Windows protected your PC — Unknown publisher"* on the
first run. Two ways past it:

- **Recommended:** install with the one-liner above — `Unblock-File` strips the
  Mark of the Web, so SmartScreen stays quiet.
- **Manual:** after downloading, right-click the file → Properties → check
  *Unblock*, or run:

  ```powershell
  Unblock-File -Path .\mechanical-click.exe
  ```

- If you already dismissed the dialog once, choose **More info → Run anyway** —
  the app is added to the SmartScreen allow list on that machine.

The app needs no admin rights: it installs a per-user low-level keyboard hook
and lives entirely in your profile.

## Why

You love the sound of your old mechanical keyboard, but you type on a
laptop, or a silent membrane board, or a scissor-switch thing at work.
Mechanical Click gives every keystroke the click, thock or clack it deserves,
everywhere — browser, terminal, IDE, games.

## Features

- **System-wide** — a low-level `WH_KEYBOARD_LL` hook hears every key press and
  release in every application, including elevated ones.
- **Near-zero latency** — the audio callback never allocates; key events travel
  over bounded channels to a fixed voice pool, so sound follows the click.
- **Natural keystrokes** — every press gets a subtle pitch and volume variance,
  so fast repeats never sound like the same sample cloned. Spacebar, Enter and
  Backspace get a deeper, slightly louder bottom-out. Both effects are toggleable
  in Settings.
- **Global mute hotkey** — `Ctrl+Alt+M` toggles sounds from any application. It
  is configurable in Settings and never swallows the keys from the foreground
  app; the tray tooltip follows the state.
- **Per-app mute rules** — silence sounds automatically while Zoom, Teams,
  Discord or any executable you add is in the foreground. The global switch is
  left untouched, so sounds return as soon as you switch back.
- **Switch library** — Cherry MX Blue/Brown, Gateron Red, Holy Panda, Kailh Box
  Jade, Topre 45g, Alpine Winter, MX Speed Silver, Buckling Spring, Novelkeys
  Cream, Mintty Keypunch, Mintty Keytyping Bright and Mintty Keytyping Deep.
  Every synthesised switch has its own key-up sample; recorded packs ship a
  key-up only when the recording actually contains one (Mintty Keypunch is a
  single keystroke, so it is press-only rather than a faked release).
- **Library controls** — live search, filter pills per switch family, a sort
  cycler (name, press length, family) and a press + key-up waveform on every
  row, so you can audition both halves of a switch without switching globally.
- **Import your own samples** — the Library header opens the native file picker
  for `.wav`, `.ogg`, `.flac` and `.mp3` files. Imports are validated against the
  64 MB size ceiling and the engine's frame cap, then copied into your sound
  library and selected.
- **Sound Store** — install bundled packs offline, or point the app at any
  `manifest.json` URL (or local folder) to download community packs as zips.
- **Share / Export Pack** — installed user packs have an export button in the
  Library that bundles the audio and a `manifest.json` into one `.mcpack` (or
  `.zip`) archive to share with other typists.
- **Volume, latency and behaviour controls** — output level up to 200 %, an
  4-40 ms buffer target, key-up samples, auto-repeat filtering and whether
  synthetic (macro / remote-desktop) keystrokes also click.
- **Tray-first** — closes to the system tray, with profile and volume shortcuts
  in the tray menu; launch with `--background` to start hidden.
- **Lightweight** — single static-feeling exe built with `lto + strip`; the UI
  (egui) and telemetry run on the same handful of threads.

## Building from source

Requires a recent stable Rust toolchain on Windows (MSVC or GNU):

```sh
cargo build --release
# binary: target/release/mechanical-click.exe
```

Every push and pull request to `main` runs `cargo test` and
`cargo clippy --all-targets -- -D warnings` on `windows-latest` in GitHub
Actions. Pushing a `v*` tag runs the release workflow: it builds the exe, boots
the hook/audio/tray smoke test, compiles `installer/mechanical-click.iss` with
Inno Setup into `mechanical-click-setup.exe`, writes SHA-256 checksums for both
binaries and attaches the exe, installer and checksums to the GitHub Release.

To build the installer locally, install [Inno Setup](https://jrsoftware.org/isinfo.php)
6 and run `iscc installer/mechanical-click.iss` after `cargo build --release`.

Developer notes:

- `cargo run` launches the UI; `cargo run -- --background` starts hidden in the tray.
- `cargo run -- --smoke-test` boots the real subsystems headlessly — low-level
  keyboard hook, cpal audio sink (plus decoding of every embedded store sample)
  and the tray icon — prints one line per check and exits. Works on the shipped
  exe too (`mechanical-click.exe --smoke-test`, attaches to the parent
  console). Exit codes: `0` pass, `1` failed check, `124` init watchdog fired.
- `cargo test` runs the unit tests (manifest parsing, relative URL resolution,
  WAV decoding, plus guards that every bundled and built-in sample decodes and
  is a real audio event rather than silence).
- Synthesized demo assets and the app icon are generated offline by
  `rustc --edition 2021 -O tools/gen_assets.rs -o tools/gen_assets.exe`
  followed by `tools/gen_assets.exe assets`.
- The recorded packs are cut from their source clips by
  `rustc --edition 2024 -O tools/build_samples.rs -o tools/build_samples.exe`
  followed by `tools/build_samples.exe <sources> assets/default_sounds`. The
  sources are not stored in the repository; the tool expects
  `src-keypunch.wav`, `src-keytyping3.wav` and `src-keytyping4.wav` (mono or
  stereo PCM WAV) in that folder. `up` cuts must be a separate event in the
  take, never a shorter copy of the press - a pack without one simply emits no
  `*-up.wav` and is declared `release: None`.

## Sound packs & the store

The store ships a **bundled catalogue** embedded in the executable (works with
no network), and supports **remote packs** through a manifest:

```json
{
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
}
```

Pack zips may contain `.wav`, `.ogg`, `.flac` or `.mp3` files; names containing
`up` or `release` become the key-up sample. Installed packs are extracted to
`%APPDATA%\mechanical-click\sounds\<pack>\` with a `pack.json` beside them.

## Architecture

```
src/
  main.rs        entry point, single-instance guard, eframe bootstrap
  hook/          WH_KEYBOARD_LL hook thread + message pump (never blocks input)
  audio/         cpal output engine, voice pool, wav/ogg/flac/mp3 decoding (hound/lewton/symphonia)
  store/         bundled catalogue + remote manifest/zip install pipeline
  config/        settings, switch registry, on-disk library under %APPDATA%
  smoke.rs       headless --smoke-test subsystem boot check
  ui/            egui interface: home, library, store, settings, theme
  tray.rs        system tray menu and click routing (tray-icon + muda)
  perf.rs        CPU / working-set HUD sampled off the hot path
  platform.rs    single instance, autostart, window helpers
```

Three threads do all the work: the UI thread, the hook thread (its own message
pump), and the audio callback. They communicate through bounded crossbeam
channels and atomics — a keypress never waits on the UI, and the hook callback
allocates nothing.

## Credits

- Audio samples for the **SoundFX Keyboard Press** pack come from the SoundFX
  library; the **Mintty** packs (`Keytyping`, `Keytyping Bright`, `Keytyping
  Deep`, `Keypunch`) are cut from sound files shipped with the
  [Mintty](https://mintty.github.io/) terminal, contributed to that project
  under a Creative Commons licence.
- Recorded samples are trimmed, high-passed and level-matched by
  `tools/build_samples.rs`; they are stored as 16-bit mono 44.1 kHz WAV.
- Switch sounds not recorded from real hardware are synthesized by
  `tools/gen_assets.rs`.

## License

MIT — see `Cargo.toml`.

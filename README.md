# FlowLocal

100% local, offline voice dictation for macOS built with Rust, Tauri 2, and `whisper.cpp` (`whisper-rs`).

No account, no cloud audio upload, no subscription, and no network crates in the runtime dependency tree.

![FlowLocal Preview](docs/preview.png)

## Features

- **On-device speech recognition**: runs `ggml-large-v3-turbo.bin` locally on your Mac, with Metal GPU acceleration on Apple Silicon and CPU execution on Intel Macs.
- **Global shortcuts & Flow Bar**: hold `fn` (or `Right Option` / `Right Command`), use hands-free `fn + Space`, `Hold or Toggle`, or `Toggle` activation modes, and press `Esc` to cancel.
- **Voice Activity Detection (VAD)**: trims silence with `earshot` before Whisper runs, reducing false hallucinations on short taps.
- **Deterministic local formatting**: cleans speech fillers, collapses stutters, filters non-speech markers, and applies your custom **Dictionary** (exact + optional fuzzy/phonetic matching) and **Snippets**.
- **Privacy & paste safety**: detects macOS Secure Input fields, preserves and restores your clipboard cleanly, and verifies offline guarantees via `scripts/offline.sh`.
- **Optional Wispr Flow import**: read-only one-time import of existing local dictation history, dictionary words, and snippets.
- **Release updates**: optional GitHub Releases update check using macOS `/usr/bin/curl`, SHA-256 verification, and `codesign`.

## Requirements

- **macOS 12 (Monterey) or newer**
- **Apple Silicon (`arm64`)**: recommended; uses Metal GPU acceleration and has prebuilt release archives.
- **Intel (`x86_64`)**: supported in CPU mode (`metal` disabled automatically). If a release does not include a `-x86_64.zip` archive, build from source using `scripts/install.sh`.
- ~1.7 GB free disk space for the `ggml-large-v3-turbo.bin` speech model.

## Install (macOS)

```bash
cd ~/Downloads && curl -fsSLO https://github.com/jcamilo33/flowlocal-releases/releases/latest/download/install.sh && bash install.sh
```

The installer script verifies SHA-256 checksums for both the speech model and the app archive, verifies the app signature (`codesign --verify --strict`), installs `FlowLocal.app` into `/Applications`, and clears `com.apple.quarantine`.

> **Permissions:** On first launch, grant **Microphone** access when prompted and enable **FlowLocal** under **System Settings > Privacy & Security > Accessibility** so global shortcuts and pasting work across apps.
>
> **Note on Gatekeeper:** Releases are signed without an Apple Developer ID notarization certificate. The `install.sh` script handles quarantine removal after verifying the SHA-256 checksum and signature; if you unzip a release manually, remove quarantine with `xattr -dr com.apple.quarantine /Applications/FlowLocal.app`.

## Build & Test from Source

Prerequisites: Xcode Command Line Tools (`xcode-select --install`), Rust (`cargo`), `cmake` (`brew install cmake`, needed by `whisper-rs-sys`), and Node.js 20+ (for UI tests and version lookup).

```bash
# Install UI test dependencies (required once after cloning)
npm ci --prefix ui

# Build release bundle and install to /Applications
scripts/install.sh

# Run workspace checks
scripts/prove.sh core
scripts/prove.sh shell
scripts/prove.sh ui
scripts/prove.sh offline
scripts/prove.sh build

# Run Whisper integration tests (requires model in ~/Library/Application Support/FlowLocal/ggml-large-v3-turbo.bin)
scripts/prove.sh engine

# Package distributable zip + dist/install.sh
scripts/package.sh
```

To build for Intel (`x86_64`) on an Intel Mac (or cross-compile with `x86_64-apple-darwin` installed):

```bash
FLOWLOCAL_ARCH=x86_64 scripts/package.sh
```

## For LLMs & Coding Agents (Automated Install)

You can ask any coding agent or LLM with terminal access to install or build FlowLocal using the repo link (`https://github.com/jcamilo33/flowlocal`):

> "Clone or install FlowLocal from `https://github.com/jcamilo33/flowlocal` on this Mac following the README. Use `install.sh` on Apple Silicon, or build from source on Intel (`cmake`, `cargo`, `node`, `npm ci --prefix ui`, `scripts/install.sh`), ensure `ggml-large-v3-turbo.bin` is downloaded to `~/Library/Application Support/FlowLocal/`, run the verification checks, and tell me when Accessibility and Microphone permissions are ready to grant."

Agent checklist (non-interactive):

1. **Apple Silicon (`arm64`) binary install (fastest)**:
   ```bash
   cd ~/Downloads && curl -fsSLO https://github.com/jcamilo33/flowlocal-releases/releases/latest/download/install.sh && bash install.sh
   ```
2. **Source install (`arm64` or Intel `x86_64`)**:
   ```bash
   command -v cmake >/dev/null || brew install cmake
   git clone https://github.com/jcamilo33/flowlocal.git
   cd flowlocal
   npm ci --prefix ui
   scripts/prove.sh core && scripts/prove.sh shell && scripts/prove.sh ui && scripts/offline.sh
   mkdir -p "$HOME/Library/Application Support/FlowLocal"
   curl -fL --retry 3 -C - -o "$HOME/Library/Application Support/FlowLocal/ggml-large-v3-turbo.bin" \
     "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo.bin"
   echo "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69  $HOME/Library/Application Support/FlowLocal/ggml-large-v3-turbo.bin" | shasum -a 256 -c -
   scripts/install.sh
   open -n /Applications/FlowLocal.app
   ```
3. **Human step**: macOS requires user approval for **Microphone** (system prompt) and **System Settings > Privacy & Security > Accessibility** before global `fn` hotkeys and pasting work.

## Architecture

- `crates/core`: pure business rules, formatting pipeline, dictionary/snippets, settings, and SQLite store (`flowlocal-core`).
- `crates/engine`: `whisper.cpp` bindings via `whisper-rs` and `earshot` VAD (`flowlocal-engine`).
- `src-tauri`: macOS Tauri 2 shell (global hotkeys, audio capture, clipboard paste, Flow Bar, tray, updater).
- `ui`: static HTML/CSS/JS frontend and Node test suite.

## License

[MIT](LICENSE)

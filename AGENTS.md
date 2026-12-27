# FlowLocal

Ditado por voz local para macOS: Rust (Tauri 2 + whisper.cpp), sem rede e sem cota.

- `crates/core` - regras e SQLite, sem UI; `cargo test -p flowlocal-core`
- `crates/engine` - whisper.cpp via `whisper-rs`; o teste usa o modelo em `~/Library/Application Support/FlowLocal/ggml-large-v3-turbo.bin`
- `src-tauri` - casca do app (atalhos, áudio, colagem, janelas)
- `ui` - telas estáticas; testes com `node --test ui/tests/`

O `cargo` desta máquina fica em `~/.rustup/toolchains/stable-aarch64-apple-darwin/bin` e não está no PATH; `scripts/prove.sh` cuida disso.

Commits: Conventional Commits 1.0.0.

## tlc-spec-lean

mutations: 3

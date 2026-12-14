# CLAUDE.md

Project: `tapeta`, a TUI-style statistics wallpaper for Wayland/KDE (Rust workspace).

- Rules: follow docs/STYLE.md (authoritative). Architecture & roadmap: docs/ARCHITECTURE.md.
- Cargo lives in ~/.cargo/bin: prefix commands with `export PATH="$HOME/.cargo/bin:$PATH"`.
- Before finishing any change: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
- Code/comments/commits in English; docs in Polish.
- Record architectural decisions as ADRs in docs/adr/.

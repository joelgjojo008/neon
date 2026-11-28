# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: M1 — Core Feel
- **Toolchain**: Rust `1.100.1` (`stable-aarch64-apple-darwin`), Bevy `0.20.1`, macOS 27.2.1 (Apple M5, Aqua WindowServer)

## Done
- Environment & GPU/WindowServer verified (`Aqua` session, Apple M5 Metal 4).
- Rust toolchain (`rustc`, `cargo`, `clippy`, `rustfmt`) installed.
- Local git repository initialized on `main`.
- `Cargo.toml` + `Cargo.lock` locked with Bevy `0.20.1`, `serde 1.0.229`, `serde_json 1.0.154`, `rand 0.10.4`, `rand_chacha 0.10.0`, `directories 6.0.0`.
- Engine spike verified: Metal window, custom WGSL `Material2d`, `Hdr` + `Bloom` + `ChromaticAberration`, synthesized WAV audio playback, `Screenshot` PNG capture, and headless `MinimalPlugins` `FixedUpdate` test.
- `PLAN.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `TUNING_LOG.md`, `LICENSE` created.

## In Progress
- Milestone 1 (`M1 CORE FEEL`): module skeleton, `GameState`/`ActiveRun`, `data::tuning`, player movement/dash/shooting, basic Scout enemy FSM, health/damage/post-hit grace, death/restart, camera follow/shake, minimal HUD, and M1 headless leak/combat tests.

## Next
- Complete M1 verification (`cargo test`, `cargo clippy --all-targets -- -D warnings`, manual/visual screenshot pass) and tag `m1-core-feel`.

## Known Bugs
- None recorded yet.

## Commands
- Tests: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt --check`
- Headless bot sim (available in M5/M6): `cargo run --release -- --sim --runs 200 --seed-start 1`

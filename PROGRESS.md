# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: Complete (M1–M6 Verified)
- **Toolchain**: Rust `1.100.1` (`stable-aarch64-apple-darwin`), Bevy `0.20.1`, macOS 27.2.1 (Apple M5, Aqua WindowServer)

## Done
- Environment, Rust toolchain, git repo, `Cargo.toml`/`Cargo.lock`, and Bevy `0.20.1` engine spike verified (`a2bc090`).
- `PLAN.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `TUNING_LOG.md`, `README.md`, `MANUAL_QA.md`, `LICENSE`.
- **M1 CORE FEEL** (`tag: m1-core-feel`): `GameState` + `ActiveRun` cleanup, `TileMap` collision/LOS, player movement/dash/Pulse Pistol, Scout FSM, procedural `Mesh2d`/WGSL grid/Bloom/ChromaticAberration/WAV SFX, Menu/HUD/Pause/GameOver UI (`3/3` tests passing).
- **M2 BREACH** (`tag: m2-breach`): EnergyPool + EnergyOrbs, TraceMeter (`50` drone / `80` firewall), Breach Mode slow-mo (`0.15x`), Turret/Camera/Door/Enemy/Panel+Tank hacks, all 5 named Chain Reactions (`5/5` tests passing; `m2_breach.png` visually inspected).
- **M3 ECOSYSTEM** (`tag: m3-ecosystem`): All 6 enemy archetypes, grid A* with door invalidation, squad roles, separation steering, 1/4 staggered LOS, delayed comms alert propagation, all 4 weapons (`Pulse Pistol`, `Scatter Shotgun`, `Rapid SMG`, `Energy Lance`), encounter recipes (`6/6` tests passing).
- **M4 GENERATION + UPGRADES** (`tag: m4-procgen-upgrades`): Graph-first 4-sector generator, 14 ASCII templates with rotation/mirroring + startup validator, BFS connectivity validator, deterministic `structural_hash`, handcrafted fallback, seamless portal room transitions, lockdown doors, Breach Key + Gate + Shop + Repair + Extraction, 28 run upgrades across 5 categories, `RunModifiers` stacking math, `UpgradeSelect` cards + rerolls, menu seed input, minimap, objective compass (`3/3` tests including 200-seed sweep passing).
- **M5 BOSS + META + SAVE** (`src/boss/mod.rs`, `src/progression/mod.rs`, `src/save/mod.rs`):
  - **The Architect** 3-phase encounter (`Deployment`, `Lockdown`, `Purge`), 2 hackable Core Nodes, telegraphed Lockout Pulse & Purge Surge, and 20s post-boss Extraction Collapse countdown.
  - **The Cache** MetaShop (`13` permanent weapon/hack/pool/escalation/tiered upgrades), run fragment settlement, and `Victory` epilogue/credits UI.
  - Versioned atomic JSON save (`SAVE_VERSION = 2`) with `tmp -> sync_all -> .bak -> rename`, primary corruption recovery from `.bak`, and `v1 -> v2` migration (`4/4` M5 tests passing).
- **M6 POLISH + QA + DOCS** (`src/debug/mod.rs`, `src/audio/mod.rs`, `src/ui/mod.rs`, `src/main.rs`):
  - Synthesized 3-layer adaptive procedural music (`Calm`, `Combat`, `Boss`), expanded `Settings` menu (volumes, reduce motion, photosensitivity-safe mode, screen shake, keybinding toggle), `F3` telemetry overlay, stuck-rescue safety net, and headless tactical autoplay bot + `--sim` CLI sweep.
  - Verified: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` (0 warnings), `21/21` headless integration tests passing, `cargo build --release`, `50`-run release bot sweep (`avg_step_us=253.3`, `p99_step_us=348.8`), and clean windowed capture execution.

## Known Caveats / Manual Verification Items
- Windowed M6 screenshot capture ran on Metal (`Apple M5`) while the test machine's display lock screen was active (after M3 `m2_breach.png` had already been visually verified non-black prior to screen lock), causing compositor output to capture black PNGs (`56997 B`). Human visual QA on an unlocked session should confirm final HUD/Cache visuals per `MANUAL_QA.md`.

## Commands
- Format check: `cargo fmt --check`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Tests: `cargo test`
- Release build: `cargo build --release`
- Headless bot sim: `./target/release/neon_breach --sim --runs 50 --seed-start 1`

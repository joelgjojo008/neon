# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: M5 — Boss, Meta Progression & Save System
- **Toolchain**: Rust `1.100.1` (`stable-aarch64-apple-darwin`), Bevy `0.20.1`, macOS 27.2.1 (Apple M5, Aqua WindowServer)

## Done
- Environment, Rust toolchain, git repo, `Cargo.toml`/`Cargo.lock`, and Bevy `0.20.1` engine spike verified.
- `PLAN.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `TUNING_LOG.md`, `LICENSE` created.
- **M1 CORE FEEL** (`tag: m1-core-feel`): GameState + ActiveRun cleanup, TileMap collision/LOS, Player movement/dash/Pulse Pistol, Scout FSM, procedural Mesh2d/WGSL grid/Bloom/ChromaticAberration/WAV SFX, Menu/HUD/Pause/GameOver UI, 3 passing tests.
- **M2 BREACH** (`tag: m2-breach`): 5 hack target types, EnergyPool + TraceMeter, Breach Mode slow-mo + cursor arc, all 5 named chain reactions, 5 passing tests, visual screenshot verified.
- **M3 ECOSYSTEM** (`tag: m3-ecosystem`): All 6 enemy archetypes + grid A* + squad flanking/separation + staggered perception + delayed alert comms + all 4 weapons, 6 passing tests.
- **M4 GENERATION + UPGRADES** (`tag: m4-procgen-upgrades`):
  - Graph-first 4-sector generator (`src/procedural/mod.rs`) with 14 ASCII templates (`src/procedural/templates.rs`), rotation/mirroring, startup template validator, BFS connectivity validator, deterministic `structural_hash`, handcrafted fallback, seamless portal room transitions, room lockdown, Breach Key + Gate + Shop + Repair + Extraction interactables.
  - 28 distinct upgrades across Offense, Defense/Mobility, Hacking, Weapon Mods, and Cursed categories (`src/data/upgrades.rs`, `src/upgrades/mod.rs`), bounded stacking modifiers (`RunModifiers`), weighted card draft + rerolls (`GameState::UpgradeSelect`).
  - Menu seed text entry + campaign toggle, HUD objective compass pip + node minimap, and interactable neon visuals.
  - Verified: `cargo clippy --all-targets -- -D warnings`, all 17 headless tests (`m1` 3 + `m2` 5 + `m3` 6 + `m4` 3, including 200-seed zero-fallback determinism & connectivity sweep).

## In Progress
- Milestone 5 (`M5 BOSS + META + SAVE`): 3-phase `The Architect` boss + 20s extraction collapse countdown + Victory epilogue/credits + `The Cache` MetaShop + Escalation + atomic save/recovery/migration + headless bot baseline.

## Known Bugs
- None recorded yet.

## Commands
- Tests: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt --check`
- Headless bot sim (available in M5/M6): `cargo run --release -- --sim --runs 200 --seed-start 1`

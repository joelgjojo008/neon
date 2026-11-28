# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: M2 — System Breach
- **Toolchain**: Rust `1.100.1` (`stable-aarch64-apple-darwin`), Bevy `0.20.1`, macOS 27.2.1 (Apple M5, Aqua WindowServer)

## Done
- Environment, Rust toolchain, git repo, `Cargo.toml`/`Cargo.lock`, and Bevy `0.20.1` engine spike verified.
- `PLAN.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `TUNING_LOG.md`, `LICENSE` created.
- **M1 CORE FEEL** (`tag: m1-core-feel`):
  - `GameState` + `ActiveRun` `ComputedStates` with `DespawnOnExit(ActiveRun)` state-scoped cleanup.
  - Tile grid (`TileMap`) with smooth circle-vs-tile wall sliding and LOS raycast.
  - Player acceleration/deceleration, dash (`0.18 s`, `520 px/s`, `1.2 s` CD, `0.15 s` i-frames, input buffering), post-hit grace (`0.5 s`), Pulse Pistol (`14` dmg, `0.4 s` charge -> `2x` dmg + `1` pierce).
  - Unified `Enemy` FSM (`Scout`) with vision cone + LOS + hearing perception (no omniscience) and telegraphed dash lunge.
  - Procedural `Mesh2d` actors, custom WGSL `FloorGridMaterial`, `Hdr` + `Bloom` + `ChromaticAberration` pulse, trauma camera follow/shake, pooled particles & projectiles, startup WAV synth SFX, Menu/HUD/Pause/GameOver UI.
  - Verified: `cargo clippy --all-targets -- -D warnings`, 3 headless tests (`stationary_player_dies_to_enemy`, `repeated_50x_restart_no_entity_leak` across 50 restarts, `player_can_dash_and_kill_scout`), and visual inspection of `m1_menu.png` + `m1_combat.png`.

## In Progress
- Milestone 2 (`M2 BREACH`): Energy/Trace mechanics, Breach Mode (`Q` / `RMB` `0.15x` slow-mo via `Time<Virtual>`, `1.5 s` cap, `2 s` CD, Tab/number/click selection), hackable Turret, Camera (Reveal/Decoy + LOS relay), Door (Open/Lock), Enemy (Disrupt/Control/Overload), Environment (electric floor panels, coolant/barrier), Chain Reactions (all 5 tracked with `CHAIN xN`), hack beam VFX/SFX, refusal feedback, and M2 automated tests.

## Next
- Complete M2 verification (`cargo test`, `cargo clippy --all-targets -- -D warnings`, visual Breach Mode screenshot check) and tag `m2-breach`.

## Known Bugs
- None recorded yet.

## Commands
- Tests: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt --check`
- Headless bot sim (available in M5/M6): `cargo run --release -- --sim --runs 200 --seed-start 1`

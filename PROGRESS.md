# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: M3 — Enemy Ecosystem & Weapons
- **Toolchain**: Rust `1.100.1` (`stable-aarch64-apple-darwin`), Bevy `0.20.1`, macOS 27.2.1 (Apple M5, Aqua WindowServer)

## Done
- Environment, Rust toolchain, git repo, `Cargo.toml`/`Cargo.lock`, and Bevy `0.20.1` engine spike verified.
- `PLAN.md`, `DECISIONS.md`, `ARCHITECTURE.md`, `TUNING_LOG.md`, `LICENSE` created.
- **M1 CORE FEEL** (`tag: m1-core-feel`): GameState + ActiveRun cleanup, TileMap collision/LOS, Player movement/dash/Pulse Pistol, Scout FSM, procedural Mesh2d/WGSL grid/Bloom/ChromaticAberration/WAV SFX, Menu/HUD/Pause/GameOver UI, 3 passing tests.
- **M2 BREACH** (`tag: m2-breach`):
  - EnergyPool (`100`, `6/s`, `1.0 s` post-hack pause), `EnergyOrb` pickups, TraceMeter (`0–100`, `>=50` drone dispatch, `>=80` `+50%` firewall cost, `2/s` out-of-combat decay).
  - Breach Mode (`Q` / `RMB` `0.15x` `Time<Virtual>` slow-mo, `1.5 s` real-time cap, `2.0 s` CD, `Tab`/`1-3`/hover/click selection, cursor countdown arc, scan-line overlay, first-run tutorial hint).
  - All 5 hack target types: Turret (`Override`/`Overclock`), Camera (`Reveal`/`Decoy` + LOS-free relay), Door (`Open`/`Lock`), Enemy (`Disrupt`/`Control`/`Overload` + Elite resistance), Environment (linked `ElectricPanel` network, `ExplosiveTank`).
  - All 5 named §4.4 chain reactions (`CHAIN xN` callouts, `+10%` dmg/link, Trace reduction) + sine hack beams, fail rings, and distinct procedural SFX.
  - Verified: `cargo clippy --all-targets -- -D warnings`, all 8 headless tests (`m1_core_feel` + `m2_breach`), and visual inspection of `m2_breach.png` (fixed em-dash tofu glyph).

## In Progress
- Milestone 3 (`M3 ECOSYSTEM`): All 6 enemy types (`Scout`, `Drone`, `Hunter`, `Sniper`, `Tank`, `Elite`) with alert propagation delay (`0.3-0.6 s`), grid A* pathfinding with door invalidation + squad roles + separation steering, all 4 weapons (`Pulse Pistol`, `Scatter Shotgun`, `Rapid SMG (Flux)`, `Energy Lance`) + scroll/slot switching, wave spawner recipes + room lockdown/clear flow + health/energy pickups.

## Next
- Complete M3 verification (`cargo test`, `cargo clippy --all-targets -- -D warnings`) and tag `m3-ecosystem`.

## Known Bugs
- None recorded yet.

## Commands
- Tests: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt --check`
- Headless bot sim (available in M5/M6): `cargo run --release -- --sim --runs 200 --seed-start 1`

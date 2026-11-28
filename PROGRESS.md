# NEON//BREACH — Progress Tracker

## Current Status
- **Active Phase**: M4 — Procedural Generation & Upgrades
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
- **M3 ECOSYSTEM** (`tag: m3-ecosystem`):
  - All 6 enemy archetypes (`Scout`, `Drone`, `Hunter`, `Sniper`, `Tank`, `Elite`) with distinct behaviors, Tank 70% frontal shield, Drone crash impact onto ground enemies, Sniper laser telegraph + retreat, Hunter flanking burst, Elite mixed dash/burst phases.
  - Grid A* pathfinder (`src/enemies/nav.rs`) with hazard-cell avoidance + `TileMap.nav_version` invalidation on Door lock/open, squad roles (`Suppressor`, `FlankerLeft`, `FlankerRight`), separation steering, 1/4 staggered LOS checks, and delayed comms alert propagation (`0.32-0.56 s`).
  - All 4 weapons (`Pulse Pistol`, `Scatter Shotgun` 7 pellets & interruptible per-shell reload, `Rapid SMG` heat + overheat lock + Perfect Vent `R` boost, `Energy Lance` 0.6s charge / 12E / piercing beam / +50% anti-shield & turret), plus mouse-wheel cycling & slot keys `1-4`.
  - Curated encounter recipes (`Pincer`, `Fortress`, `Pursuit`, `Gridlock`, `Vanguard`) and rare repair pickups.
  - Verified: `cargo clippy --all-targets -- -D warnings`, all 14 headless tests (`m1_core_feel` 3 + `m2_breach` 5 + `m3_ecosystem` 6).

## In Progress
- Milestone 4 (`M4 GENERATION + UPGRADES`): Graph-first 3-sector generator, 12+ ASCII room templates + rotation/mirroring + validation/fallback + 1000-seed property tests, Breach Key + Gate + Sector transitions + lockdown doors, seed entry, minimap + compass pip, 24+ run upgrades + UpgradeSelect UI + Shop/Repair rooms.

## Next
- Complete M4 and tag `m4-procgen-upgrades`.

## Known Bugs
- None recorded yet.

## Commands
- Tests: `cargo test`
- Lint: `cargo clippy --all-targets -- -D warnings`
- Format: `cargo fmt --check`
- Headless bot sim (available in M5/M6): `cargo run --release -- --sim --runs 200 --seed-start 1`

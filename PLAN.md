# NEON//BREACH — Development Plan

## Goal
Build **NEON//BREACH**, a cyberpunk top-down tactical-hacking action roguelite in Rust + Bevy (`0.20.1`), 100% procedural visuals and synthesized audio (zero external assets), deterministic seeded simulation separable from rendering (`MinimalPlugins` headless capable), targeting 60 FPS on Apple Silicon macOS.

## Pinned Tech Stack
- Rust `1.100.1` (edition `2024`)
- `bevy = "=0.20.1"` (`default-features = false`, `features = ["2d", "ui", "audio", "wav"]`; optional `dev` feature for `bevy/dynamic_linking`)
- `serde = "=1.0.229"` (`derive`), `serde_json = "=1.0.154"`
- `rand = "=0.10.4"`, `rand_chacha = "=0.10.0"`
- `directories = "=6.0.0"`

## Architecture Summary
- Dual library (`src/lib.rs`) + thin binary (`src/main.rs`) crate layout.
- Fixed 60 Hz deterministic simulation in `FixedUpdate` separated from rendering, interpolation, audio, and UI in `Update`.
- Four seeded `ChaCha8Rng` streams: `GenerationRng`, `CombatRng`, `LootRng`, `CosmeticRng`.
- Ordered system sets in `FixedUpdate`:
  `Input -> AiPerception -> Movement -> CombatCollision -> Hacking -> StatusCleanup`
  and in `Update`:
  `CameraVfx -> UiSync`.
- Single source of truth for tunables in `src/data/tuning.rs`.

## Milestones
1. **Engine Spike (Pre-M1)**
   - Verify Bevy `0.20.1` windowing, `Mesh2d` + custom `Material2d` WGSL/WESL shader, HDR + `Bloom`, in-memory WAV audio synthesis playback, `Screenshot` capture, and `MinimalPlugins` headless simulation.
2. **M1 — Core Feel**
   - `GameState` machine + `CleanupOnExit` / `DespawnOnExit`.
   - Tile room arena, player movement (accel/decel, diagonal norm, wall slide), dash with i-frames + near-miss refund, Pulse Pistol, camera follow + look-ahead + trauma shake, basic enemy FSM (`Scout`), health/damage/post-hit grace, death/restart, minimal HUD.
   - Exit check: headless test where an enemy kills stationary player and 50x restart leaks zero entities/resources.
3. **M2 — System Breach**
   - Energy (100 max, 6/s regen, 1s pause) + kill energy orbs + Trace (0–100, thresholds at 50/80, decay).
   - Breach Mode (`Q` / `RMB` slow-mo `0.15x` via `Time<Virtual>`, 1.5s cap, 2s cooldown, Tab/number/click selection, cursor arc).
   - Hack targets: Turret (`Override`/`Overclock`), Camera (`Reveal`/`Decoy` + LOS relay), Door (`Open`/`Lock`), Enemy (`Disrupt`/`Control`/`Overload`), Environment (electric floor panels, barriers, coolant tanks).
   - Chain reaction system (`CHAIN xN` callouts, +10% dmg & trace reduction, capped at 6) + failure feedback + tutorial prompt.
   - Exit check: tests for cost/expiry/refusal + chain reactions 1 & 2.
4. **M3 — Enemy Ecosystem & Weapons**
   - Full 6 enemy types (`Scout`, `Drone`, `Hunter`, `Sniper`, `Tank`, `Elite`) on unified data-driven FSM + perception (vision cone + raycast LOS, hearing noise events, 8s memory decay, delayed alert propagation, hazard avoidance, no omniscience).
   - Grid A* with door invalidation + squad flanking/suppressing + separation steering.
   - All 4 weapons (`Pulse Pistol`, `Scatter Shotgun`, `Rapid SMG (Flux)`, `Energy Lance`) + swap time + pooled projectiles & spatial hash.
   - Room lockdown/clear flow + wave recipes + pickups + all 5 chain reactions.
   - Exit check: FSM transition tests + no-omniscience test + all 5 chain reaction tests.
5. **M4 — Procedural Generation & Upgrades**
   - Graph-first generator (3 sectors x 6–9 rooms: Start, Combat, Hack-Puzzle, Treasure, Shop, Rest/Repair, Elite, Gate, Extraction nodes) + Sector 4 prep + Boss arena.
   - 12+ ASCII room templates with rotation/mirroring, startup validation, 1000-seed validator + deterministic structural hash + retry cap + handcrafted fallback.
   - Seed entry, minimap, objective/compass HUD.
   - 26+ run upgrades across Offense, Defense/Mobility, Hacking, Weapon Mods, Cursed, with stacking math & rerolls.
   - Exit check: 1000-seed validity + determinism tests + upgrade math tests.
6. **M5 — Boss, Meta Progression & Save System**
   - **The Architect** (1500 HP, 3 phases: Deployment, Lockdown, Purge with core nodes & lockout pulse) + extraction countdown (20s collapse) + victory epilogue/credits + death summary.
   - Data Fragments economy + **The Cache** meta shop (SMG/Lance unlocks, 5 permanent hack unlocks, tiered starting bonuses, pool unlocks, Escalation tiers).
   - Versioned atomic JSON save (`~/Library/Application Support/neon-breach/` on macOS) with `.bak` corruption recovery and schema migration.
   - Exit check: headless bot reaches/defeats boss; full save test suite passes.
7. **M6 — Polish, Autoplay QA & Release Readiness**
   - Animated floor grid shader, chromatic aberration / glitch dissolve, hit sparks, pooled particle budget (<=600), full procedural SFX bank + adaptive 3-layer procedural music.
   - Settings (volume sliders, reduce motion, photosensitivity-safe mode, aim assist, key rebinding, fullscreen, vsync, resolution scale), F3 debug overlay, stuck-rescue safety net.
   - 200+ seed headless autoplay bot sweep + perf logging + visual screenshot inspection + README / ARCHITECTURE / TUNING_LOG / MANUAL_QA / LICENSE + clean-clone release build.

# NEON//BREACH

A cyberpunk top-down tactical-hacking action roguelite built in stable **Rust (`1.100.1`)** and **Bevy (`0.20.1`)** with 100% procedural visuals, custom WGSL shaders, and synthesized in-memory WAV audio (zero external art or audio files).

## Build & Run

Ensure Rust (`cargo` / `rustc`) is in `PATH`, then run:

```bash
# Release play (windowed 1280x720 -> resizable)
cargo run --release

# Fast incremental debug run
cargo run

# Headless autoplay campaign simulation sweep
cargo run --release -- --sim --runs 50 --seed-start 1
```

## Controls

| Action | Default Input |
| :--- | :--- |
| Move | `W` `A` `S` `D` |
| Aim | Mouse cursor (or Arrow keys for trackpad) |
| Fire / Charge | `LMB` (hold for Pistol charge or Energy Lance beam) |
| Dash (i-frames) | `Space` or `Shift` |
| System Breach Mode | `Q` (toggle) or hold `RMB` (`0.15x` slow-mo, `1.5s` cap) |
| Select / Cycle Hack Target | Mouse hover/click or `Tab` |
| Execute Hack Variant | `1` / `2` / `3` / `LMB` / `Enter` |
| Switch Weapon | `1`–`4` or Mouse Wheel |
| Reload / Perfect Vent | `R` |
| Interact (Gate / Cache / Shop / Medbay / Extract) | `E` |
| Pause / Resume | `Esc` |
| Telemetry Overlay | `F3` |

## Gameplay Loop & Features

1. **System Breach**: Spend Energy (`100` max, `6/s` regen, `3–5` orbs on kill) to hack **Turrets** (`Override`/`Overclock`), **Security Cameras** (`Reveal`/`Decoy` + LOS-free relay), **Bulkhead Doors** (`Open`/`Lock`), **Enemies** (`Disrupt`/`Control`/`Overload`), and **Environment Hazards** (linked electric floor panel networks, coolant tanks). Triggering tactical sequences sparks named **Chain Reactions** (`OVERLOAD -> PANEL ARC`, `TURRET -> ENERGY LOOP`, `CONTROL -> AGGRO SWAP`, `DOOR LOCK -> STAGGER`, `REVEAL -> PRECISION HIT`). Security **Trace (`0–100`)** counters spam via drone dispatches at `50` and `+50%` Firewall costs at `80`.
2. **4 Weapons & 6 Enemy Archetypes**: Pulse Pistol (charged piercing shots), Scatter Shotgun (7-pellet burst + interruptible reload), Rapid SMG (heat buildup + Perfect Vent boost), and Energy Lance (charged piercing anti-shield beam) vs Scout, Drone, Hunter, Sniper, Tank (70% frontal armor), and Elite enemies using A* navigation, staggered LOS perception, and delayed alert comms.
3. **4-Sector Procedural Facility & 28 Run Upgrades**: Graph-first seeded generation (`14` ASCII templates with rotation/mirroring, startup validation, BFS connectivity validation, and handcrafted fallback), Breach Key progression, Minimap & Objective Compass, and 28 upgrades across Offense, Defense/Mobility, Hacking, Weapon Mods, and Cursed modules.
4. **The Architect Boss & Meta Progression**: Multi-phase boss (`Deployment`, `Lockdown`, `Purge`) with hackable Core Nodes, followed by a `20 s` facility collapse extraction race. Data Fragments bank into **The Cache** persistent upgrade shop, backed by atomic JSON saves (`save.json` + `.bak` recovery + `v1 -> v2` migration).

## Verification Commands

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## License

MIT License — see [LICENSE](LICENSE).

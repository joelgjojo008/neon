# NEON//BREACH — Architecture

## Crate Layout
`neon_breach` exposes both a library (`src/lib.rs`) containing all game plugins, simulation, generation, AI, hacking, audio synthesis, UI, and save logic, and a thin binary (`src/main.rs`) that launches either the graphical Bevy `App` (`DefaultPlugins`) or headless simulation / bot sweeps (`--sim`).

```text
src/
├── main.rs            # CLI (--sim) and graphical Bevy App bootstrap
├── lib.rs             # Public exports, GameplayPluginGroup (headless-safe) + RenderAudioUiPluginGroup
├── app.rs             # Schedule system sets, fixed 60 Hz timestep, plugin wiring
├── game_state.rs      # GameState & RunSubState definitions + DespawnOnExit markers
├── data/              # Single source of truth: tuning.rs, weapons, enemies, upgrades, palette
├── player/            # Movement curves, dash/i-frames, health/grace, input mapping
├── combat/            # Damage messages, pooled projectiles, spatial hash, hit detection
├── weapons/           # Pulse Pistol, Scatter Shotgun, Rapid SMG (Flux), Energy Lance
├── enemies/           # Unified data-driven FSM, perception, A* nav, steering, 6 enemy types
├── hacking/           # Breach Mode slow-mo, energy/trace, 5 target categories, 5+ chains
├── procedural/        # Graph generator, ASCII templates, validation, seed hashing
├── world/             # Tile map, doors, turrets, cameras, hazards, pickups, objective flow
├── upgrades/          # 24+ run upgrades, stacking math, rarity-weighted selection, rerolls
├── progression/       # Data Fragments, The Cache meta shop, unlocks, Escalation tiers
├── boss/              # The Architect (3 phases), arena nodes, extraction countdown, victory
├── ui/                # Main menu, HUD, Breach overlay, upgrade cards, settings, screens
├── audio/             # Procedural waveform synth -> WAV buffers, SFX bank, 3-stem music
├── effects/           # Pooled particle engine (<=600), Material2d shaders, camera shake, post
├── save/              # Versioned atomic JSON save, .bak recovery, schema migrations
└── debug/             # F3 overlay, headless autoplay bot, perf logger, stuck-rescue
```

## Schedules & System Sets
All deterministic simulation runs in `FixedUpdate` (60 Hz) so headless tests, bot runs, and windowed play execute identical gameplay code:

```mermaid
flowchart LR
    subgraph FixedUpdate["FixedUpdate (60 Hz Simulation)"]
        Input["SimSet::Input"] --> AiPerception["SimSet::AiPerception"]
        AiPerception --> Movement["SimSet::Movement"]
        Movement --> CombatCollision["SimSet::CombatCollision"]
        CombatCollision --> Hacking["SimSet::Hacking"]
        Hacking --> StatusCleanup["SimSet::StatusCleanup"]
    end
    subgraph Update["Update (Presentation)"]
        CameraVfx["PresentationSet::CameraVfx"] --> UiSync["PresentationSet::UiSync"]
    end
    FixedUpdate --> Update
```

## Determinism Design
- Four independent `ChaCha8Rng` resources: `GenerationRng`, `CombatRng`, `LootRng`, `CosmeticRng`.
- Gameplay systems read only `GenerationRng` / `CombatRng` / `LootRng`; visual particles, camera shake jitter, and audio pitch variations read `CosmeticRng` (never mutating sim state).
- Same seed + version + meta-unlock set produces an identical sector/room/encounter layout (verified by structural hash tests across 1,000+ seeds).

## Save Schema (`save_v1`)
Stored atomically (`temp` -> `sync_all` -> `rename`) at the OS app data directory (`~/Library/Application Support/neon-breach/save.json` on macOS):
- `version: u32`
- `fragments: u64`
- `unlocks: UnlockFlags` (weapons, permanent hacks, pool expansions, escalation unlocked)
- `meta_upgrades: MetaUpgradeLevels` (tiered starting bonuses)
- `best_progress: BestProgress` (highest sector, clears, fastest win, highest escalation)
- `stats: LifetimeStats` (runs, wins, kills, hacks, max chain)
- `settings: UserSettings` (volumes, screen shake, reduce motion, photosensitivity-safe, aim assist, fullscreen, vsync, resolution scale, keybindings)
- `tutorial_flags: TutorialFlags`

## Extension Guides
- **Adding an Enemy**: Add base stats to `data/enemies.rs`, add variant to `EnemyKind`, and configure FSM behavior tags; perception, steering, and A* navigation are shared.
- **Adding a Hack**: Add target kind/variant to `hacking/types.rs`, tunable costs/durations to `data/tuning.rs`, and handler in `hacking/effects.rs`.
- **Adding an Upgrade**: Register definition in `data/upgrades.rs` and apply modifier field in `upgrades/stats.rs` (`ComputedPlayerStats`).
- **Adding a Room Template**: Append an ASCII grid template + metadata to `procedural/templates.rs`; startup tests automatically verify door symmetry, connectivity, and spawn clearance.

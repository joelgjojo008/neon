# NEON//BREACH — Architecture & Design Decisions

## D-001: Pinned Engine & Dependency Versions
- **Decision**: Pin exact crate versions in `Cargo.toml` and commit `Cargo.lock`:
  - `bevy = "=0.20.1"` (`default-features = false`, `features = ["2d", "ui", "audio", "wav", "png"]`; `dev` feature enables `bevy/dynamic_linking`)
  - `serde = "=1.0.229"` (`derive`), `serde_json = "=1.0.154"`
  - `rand = "=0.10.4"`, `rand_chacha = "=0.10.0"`
  - `directories = "=6.0.0"`
- **Why**: `0.20.1` is the latest stable Bevy release on crates.io compatible with Rust `1.100.1` and `rand 0.10` / `directories 6.0`. Disabling Bevy's `3d` feature avoids compiling PBR/Solari/glTF pipelines, dramatically improving clean and incremental build speed while keeping `2d`, `ui`, `audio`, `wav` (for in-memory synthesized WAV playback), and `png` (for `Screenshot` verification captures).
- **Alternatives rejected**:
  - `bevy` default features: brings in heavy 3D crates (`bevy_pbr`, `bevy_gltf`, `bevy_solari`) unused in a 2D top-down game.
  - `bevy 0.18` / `0.19`: older releases; `0.20.1` brings native `ChromaticAberration`, `Bloom`, `Mesh2d` + `Material2d`, and clean `Message`/`Event` separation.

## D-002: Release Profile & Unwinding
- **Decision**: `[profile.release]` uses `lto = "thin"`, `codegen-units = 1`, `strip = true` (omits `panic = "abort"` so `cargo test --release` retains unwinding compatibility if needed).
- **Why**: Brief §2.3 specifies `panic = "abort"` only if tests don't need unwinding; omitting it keeps release test execution safe with minimal binary size overhead.

## D-003: Bevy 0.20.1 API Alignment
- **Decision**: Use strictly Bevy 0.20.1 idioms across the codebase:
  - Buffered cross-system events use `#[derive(Message)]`, `MessageWriter<T>`, `MessageReader<T>`, and `app.add_message::<T>()`.
  - Observer/entity triggers use `#[derive(Event)]` / `#[derive(EntityEvent)]` and `On<T>`.
  - Camera HDR/post-processing uses `Camera2d`, `Hdr`, `Bloom`, and `ChromaticAberration` as separate components (`Hdr` is required by `Bloom`, no `Camera.hdr` field).
  - UI buttons use `bevy::ui_widgets::Button` + `Hovered` + `Pressed` + `On<Activate>` instead of deprecated `ui::widget::Button` and `Interaction`.
  - `BorderRadius` lives on `Node.border_radius`; `TextFont` uses `FontSize::Px(...)`.
  - `NextState::set_if_different` replaces `set_if_neq`; `DespawnOnExit(state)` handles state-scoped entity cleanup.
- **Why**: Verified directly against Bevy 0.16–0.20 migration guides and Bevy `0.20.1` crate source in Cargo's registry cache. Avoids deprecation warnings under `-D warnings`.

## D-004: Zero-External-Asset Shaders & Audio
- **Decision**: Synthesize PCM audio at startup into WAV byte buffers wrapped in `AudioSource { bytes: Arc<[u8]> }` (decoded via `bevy/wav`), and embed WGSL shaders directly in Rust source via `Shader::from_wgsl(...)` + `uuid_handle!`.
- **Why**: Satisfies §2.4 zero external asset files while retaining custom `Material2d` shaders (animated floor grid, hack beams, glitch dissolve) without fragile filesystem path resolution across working directories.

## D-005: Headless Simulation Separation
- **Decision**: All gameplay logic runs in `FixedUpdate` (60 Hz) inside a `CoreSimPluginGroup` / `GameplayPlugin` compatible with `MinimalPlugins + StatesPlugin + TimePlugin`, completely independent of windowing, `Assets<Mesh>`, `AudioSource`, or `UiPlugin`. Rendering/audio/UI plugins attach cleanly on top in `DefaultPlugins` mode.
- **Why**: Enables deterministic headless unit tests, 50x state-transition leak tests, and 200+ run autoplay bot sweeps at hundreds/thousands of FPS without GPU/window overhead.

## D-006: Spike Verification & ActiveRun ComputedState
- **Verified**: Throwaway Bevy `0.20.1` spike built and executed cleanly on macOS 27.2.1 (Apple M5, Metal 4): opened a window, rendered `Mesh2d` with a custom WGSL `Material2d` shader, `Hdr` + `Bloom::NATURAL` + `ChromaticAberration`, played a startup-synthesized WAV audio tone, saved `Screenshot::primary_window` PNG, and passed headless `MinimalPlugins` `FixedUpdate` test.
- **Decision**: Model the §14 `GameState` enum (`Boot`, `Menu`, `MetaShop`, `Settings`, `Loading`, `Playing`, `Paused`, `UpgradeSelect`, `GameOver`, `Victory`) alongside an `ActiveRun` `ComputedStates` active during `Playing | Paused | UpgradeSelect`. Run-scoped world entities carry `DespawnOnExit(ActiveRun)` while per-screen UI overlays carry `DespawnOnExit(GameState::...)`.
- **Why**: Preserves the exact state list from §14 while preventing pause or upgrade selection from despawning the active level/player, and guarantees 100% teardown via Bevy's built-in state-scoped cleanup whenever exiting a run (including `Playing -> Loading -> Playing` quick restarts).

## D-007: Room-Scoped Simulation Over Persistent Multi-Sector Graph
- **Decision**: Generate all 4 sectors cleanly up front into `GeneratedFacility` (`Resource`), while instantiating only the active room's entities tagged with `RoomEntity`. Crossing an unlocked portal despawns old `RoomEntity` entities (preserving Player HP/shield/weapons, Upgrades, EnergyPool, TraceMeter, and Sector graph state) and loads the target room cleanly with a `0.65 s` portal re-entry cooldown.
- **Why**: Eliminates offscreen enemy CPU/raycast overhead across 25+ rooms per run (`avg_step_us = 253.3 µs`) while preserving full persistent world/room-clear/minimap continuity.

## D-008: Dependency-Free RebindKey Enum & Save Schema v2
- **Decision**: Model customizable bindings via `RebindKey` (`serde`-derivable) instead of enabling Bevy's `serialize` feature across the whole engine crate, and bump `SAVE_VERSION = 2` with explicit `v1 -> v2` migration + `.bak` corruption recovery in `src/save/mod.rs`.
- **Why**: Keeps `Cargo.toml` lean without altering Bevy's feature graph while supporting atomic `temp -> sync_all -> .bak -> rename` saves and backward-compatible JSON upgrades.


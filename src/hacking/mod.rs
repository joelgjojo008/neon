use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::app::{PresentationSet, SimSet};
use crate::combat::Faction;
use crate::data::tuning;
use crate::enemies::{AiState, Enemy};
use crate::game_state::{ActiveRun, GameState};
use crate::player::{Player, PlayerInputState};
use crate::save::SaveData;
use crate::upgrades::RunModifiers;
use crate::world::TileMap;
use crate::world::objects::{DoorNode, SecurityCamera};

pub mod effects;

/// Categories of hackable targets in the world (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HackTargetKind {
    Turret,
    Camera,
    Door,
    Enemy,
    Environment,
}

/// Selectable quick-hack operations (§4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HackVariant {
    TurretOverride,
    TurretOverclock,
    CameraReveal,
    CameraDecoy,
    DoorOpen,
    DoorLock,
    EnemyDisrupt,
    EnemyControl,
    EnemyOverload,
    EnvTrigger,
}

impl HackVariant {
    /// Short HUD label shown in Breach Mode selection cards.
    pub fn label(self) -> &'static str {
        match self {
            Self::TurretOverride => "OVERRIDE",
            Self::TurretOverclock => "OVERCLOCK",
            Self::CameraReveal => "REVEAL",
            Self::CameraDecoy => "DECOY",
            Self::DoorOpen => "OPEN",
            Self::DoorLock => "LOCK",
            Self::EnemyDisrupt => "DISRUPT",
            Self::EnemyControl => "CONTROL",
            Self::EnemyOverload => "OVERLOAD",
            Self::EnvTrigger => "SURGE",
        }
    }

    /// One-line tactical preview shown in Breach Mode (§4.2).
    pub fn preview(self) -> &'static str {
        match self {
            Self::TurretOverride => "Ally turret for 8s; kills drop energy",
            Self::TurretOverclock => "2x fire rate for 4s then 6s burnout",
            Self::CameraReveal => "Reveal hostiles (+25% dmg) + LOS relay 10s",
            Self::CameraDecoy => "Lure nearby hostiles to investigate 6s",
            Self::DoorOpen => "Open bulkhead shortcut",
            Self::DoorLock => "Seal door 12s; force reroute or stagger",
            Self::EnemyDisrupt => "Stun target 3s",
            Self::EnemyControl => "Ally 6s; swaps enemy aggro (Elites resist)",
            Self::EnemyOverload => "1.2s fuse blast; arcs electric floor panels",
            Self::EnvTrigger => "Trigger electric panel network / detonate tank",
        }
    }
}

/// Active enemy hack mode attached as `HackedEnemyState`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnemyHackMode {
    Disrupt,
    Control,
    Overload,
}

/// Component placed on enemies currently affected by a breach hack.
#[derive(Component, Debug, Clone)]
pub struct HackedEnemyState {
    pub mode: EnemyHackMode,
    pub timer: f32,
    pub overload_detonated: bool,
}

/// Component marking enemies exposed by Camera Reveal (`+25%` precision/Lance bonus).
#[derive(Component, Debug, Clone)]
pub struct Revealed {
    pub remaining: f32,
}

/// Component marking enemies staggered by door locks or shock impacts.
#[derive(Component, Debug, Clone)]
pub struct Staggered {
    pub remaining: f32,
}

/// Marker making an entity targetable inside Breach Mode.
#[derive(Component, Debug, Clone)]
pub struct Hackable {
    pub kind: HackTargetKind,
    pub base_cost: f32,
    pub active_hack: bool,
}

impl Hackable {
    pub fn new(kind: HackTargetKind, base_cost: f32) -> Self {
        Self {
            kind,
            base_cost,
            active_hack: false,
        }
    }
}

/// Player hacking energy pool (§4.1).
#[derive(Resource, Debug, Clone)]
pub struct EnergyPool {
    pub current: f32,
    pub max: f32,
    pub regen_pause: f32,
}

impl Default for EnergyPool {
    fn default() -> Self {
        Self {
            current: tuning::ENERGY_MAX,
            max: tuning::ENERGY_MAX,
            regen_pause: 0.0,
        }
    }
}

/// Security Trace escalation meter (§4.1).
#[derive(Resource, Debug, Clone, Default)]
pub struct TraceMeter {
    pub current: f32,
    pub max: f32,
}

/// Trace threshold escalations (§4.1).
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceAlertEvent {
    DroneDispatch,
}

/// Failure reasons returned cleanly without spending energy or time (§4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HackFailReason {
    InsufficientEnergy,
    OutOfRange,
    NoLineOfSight,
    AlreadyHacked,
    BossLockedOut,
}

impl HackFailReason {
    pub fn message(self) -> &'static str {
        match self {
            Self::InsufficientEnergy => "BREACH DENIED: LOW ENERGY",
            Self::OutOfRange => "BREACH DENIED: OUT OF RANGE",
            Self::NoLineOfSight => "BREACH DENIED: NO LOS / RELAY",
            Self::AlreadyHacked => "BREACH DENIED: ALREADY HACKED",
            Self::BossLockedOut => "BREACH LOCKED OUT BY ARCHITECT",
        }
    }
}

/// Snapshot of a selectable target inside Breach Mode.
#[derive(Debug, Clone)]
pub struct BreachCandidate {
    pub entity: Entity,
    pub pos: Vec2,
    pub kind: HackTargetKind,
    pub variants: Vec<HackVariant>,
    pub effective_cost: f32,
    pub in_range: bool,
    pub has_los_or_relay: bool,
    pub already_hacked: bool,
    pub can_cast: bool,
    pub fail_reason: Option<HackFailReason>,
}

/// Live Breach Mode UX state (§4.2).
#[derive(Resource, Debug, Default)]
pub struct BreachState {
    pub active: bool,
    pub held_via_rmb: bool,
    pub real_timer: f32,
    pub cooldown_remaining: f32,
    pub lockout_remaining: f32,
    pub selected_idx: usize,
    pub candidates: Vec<BreachCandidate>,
    pub status_banner: Option<(String, f32)>,
}

impl BreachState {
    /// Returns the currently highlighted candidate, if any.
    pub fn selected(&self) -> Option<&BreachCandidate> {
        self.candidates.get(self.selected_idx)
    }

    /// Returns remaining real-time fraction `0.0..=1.0` for cursor arc rendering.
    pub fn remaining_fraction(&self) -> f32 {
        if !self.active {
            return 0.0;
        }
        (1.0 - self.real_timer / tuning::BREACH_MAX_REAL_DURATION).clamp(0.0, 1.0)
    }
}

/// Named chain reaction kinds (§4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ChainKind {
    OverloadArcPanel,
    TurretEnergyLoop,
    ControlledAggroSwap,
    DoorLockTrap,
    RevealPrecisionHit,
}

impl ChainKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::OverloadArcPanel => "OVERLOAD -> PANEL ARC",
            Self::TurretEnergyLoop => "TURRET -> ENERGY LOOP",
            Self::ControlledAggroSwap => "CONTROL -> AGGRO SWAP",
            Self::DoorLockTrap => "DOOR LOCK -> STAGGER",
            Self::RevealPrecisionHit => "REVEAL -> PRECISION HIT",
        }
    }
}

/// Tracks active chain combo count (`<= 6`) and emits `ChainReactionEvent`s.
#[derive(Resource, Debug, Default)]
pub struct ChainTracker {
    pub count: u32,
    pub timer: f32,
    pending_events: Vec<ChainReactionEvent>,
}

impl ChainTracker {
    /// Records a chain reaction link within the 3s chain window and queues HUD/audio notification.
    pub fn trigger(&mut self, kind: ChainKind, pos: Vec2) {
        if self.timer > 0.0 {
            self.count = (self.count + 1).min(tuning::CHAIN_MAX_LENGTH);
        } else {
            self.count = 1;
        }
        self.timer = tuning::CHAIN_WINDOW_SECS;
        self.pending_events.push(ChainReactionEvent {
            kind,
            chain_count: self.count,
            pos,
        });
    }

    /// Current multiplicative bonus damage from active chain links.
    pub fn damage_multiplier(&self) -> f32 {
        1.0 + (self.count as f32 * tuning::CHAIN_BONUS_PER_LINK)
    }
}

/// Request message to execute a specific hack variant on an entity.
#[derive(Message, Debug, Clone)]
pub struct HackExecuteRequest {
    pub target: Entity,
    pub variant: HackVariant,
}

/// Notification emitted on successful hack execution (for beams, SFX, and telemetry).
#[derive(Message, Debug, Clone)]
pub struct HackSucceededEvent {
    pub target: Entity,
    pub target_pos: Vec2,
    pub caster_pos: Vec2,
    pub relay_pos: Option<Vec2>,
    pub variant: HackVariant,
    pub cost: f32,
}

/// Notification emitted when a hack attempt is refused.
#[derive(Message, Debug, Clone)]
pub struct HackFailedEvent {
    pub target_pos: Vec2,
    pub reason: HackFailReason,
}

/// Named event emitted when any §4.4 chain reaction triggers (`CHAIN xN` callout).
#[derive(Message, Debug, Clone)]
pub struct ChainReactionEvent {
    pub kind: ChainKind,
    pub chain_count: u32,
    pub pos: Vec2,
}

/// Notification emitted when an OVERLOAD fuse detonates.
#[derive(Message, Debug, Clone)]
pub struct OverloadDetonatedEvent {
    pub pos: Vec2,
    pub radius: f32,
}

fn reset_hacking_resources(
    mut energy: ResMut<EnergyPool>,
    mut trace: ResMut<TraceMeter>,
    mut breach: ResMut<BreachState>,
    mut chains: ResMut<ChainTracker>,
    mut virt_time: ResMut<Time<Virtual>>,
    save: Res<SaveData>,
) {
    let bonus_energy = f32::from(save.meta_upgrades.starting_energy_tier) * 10.0;
    *energy = EnergyPool {
        current: (tuning::ENERGY_MAX * 0.8 + bonus_energy).min(tuning::ENERGY_MAX + bonus_energy),
        max: tuning::ENERGY_MAX + bonus_energy,
        regen_pause: 0.0,
    };
    *trace = TraceMeter {
        current: 0.0,
        max: tuning::TRACE_MAX,
    };
    *breach = BreachState::default();
    *chains = ChainTracker::default();
    virt_time.set_relative_speed(1.0);
}

fn ensure_realtime_on_exit(mut breach: ResMut<BreachState>, mut virt_time: ResMut<Time<Virtual>>) {
    breach.active = false;
    breach.held_via_rmb = false;
    breach.real_timer = 0.0;
    virt_time.set_relative_speed(1.0);
}

#[derive(SystemParam)]
struct HackingDecayContext<'w, 's> {
    energy: ResMut<'w, EnergyPool>,
    trace: ResMut<'w, TraceMeter>,
    breach: ResMut<'w, BreachState>,
    chains: ResMut<'w, ChainTracker>,
    enemies: Query<'w, 's, (&'static Enemy, &'static Faction)>,
    revealed: Query<'w, 's, (Entity, &'static mut Revealed)>,
    staggered: Query<'w, 's, (Entity, &'static mut Staggered)>,
    mods: Option<Res<'w, RunModifiers>>,
}

fn regen_energy_and_decay_trace(
    time: Res<Time>,
    mut commands: Commands,
    mut ctx: HackingDecayContext,
    mut chain_writer: MessageWriter<ChainReactionEvent>,
) {
    let dt = time.delta_secs();
    let regen_bonus = ctx.mods.as_ref().map_or(0.0, |m| m.energy_regen_bonus);
    if ctx.energy.regen_pause > 0.0 {
        ctx.energy.regen_pause = (ctx.energy.regen_pause - dt).max(0.0);
    } else {
        ctx.energy.current = (ctx.energy.current
            + (tuning::ENERGY_REGEN_PER_SEC + regen_bonus) * dt)
            .min(ctx.energy.max);
    }

    let in_combat = ctx.enemies.iter().any(|(e, f)| {
        *f == Faction::Enemy
            && matches!(e.state, AiState::Detect | AiState::Chase | AiState::Attack)
    });
    if !in_combat && ctx.trace.current > 0.0 {
        ctx.trace.current = (ctx.trace.current - tuning::TRACE_DECAY_PER_SEC * dt).max(0.0);
    }

    ctx.breach.lockout_remaining = (ctx.breach.lockout_remaining - dt).max(0.0);

    if ctx.chains.timer > 0.0 {
        ctx.chains.timer = (ctx.chains.timer - dt).max(0.0);
        if ctx.chains.timer <= 0.0 {
            ctx.chains.count = 0;
        }
    }
    for ev in ctx.chains.pending_events.drain(..) {
        ctx.trace.current = (ctx.trace.current - tuning::CHAIN_TRACE_REDUCTION).max(0.0);
        chain_writer.write(ev);
    }

    for (ent, mut rev) in &mut ctx.revealed {
        rev.remaining -= dt;
        if rev.remaining <= 0.0 {
            commands.entity(ent).remove::<Revealed>();
        }
    }
    for (ent, mut stag) in &mut ctx.staggered {
        stag.remaining -= dt;
        if stag.remaining <= 0.0 {
            commands.entity(ent).remove::<Staggered>();
        }
    }
}

#[derive(SystemParam)]
struct BreachRealtimeInputs<'w, 's> {
    real_time: Res<'w, Time<Real>>,
    virt_time: ResMut<'w, Time<Virtual>>,
    keys: Option<Res<'w, ButtonInput<KeyCode>>>,
    mouse: Option<Res<'w, ButtonInput<MouseButton>>>,
    input: ResMut<'w, PlayerInputState>,
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras_2d: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<Camera2d>>,
    player_q: Query<'w, 's, &'static Transform, With<Player>>,
}

#[derive(SystemParam)]
struct BreachScanQueries<'w, 's> {
    energy: Res<'w, EnergyPool>,
    trace: Res<'w, TraceMeter>,
    save: Res<'w, SaveData>,
    map: Res<'w, TileMap>,
    hackables: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            &'static Hackable,
            Option<&'static DoorNode>,
        ),
    >,
    sec_cams: Query<'w, 's, (&'static SecurityCamera, &'static Transform)>,
    mods: Option<Res<'w, RunModifiers>>,
}

/// Real-time Breach Mode controller: handles `Q`/`RMB` slow-mo, candidate scanning, `Tab`/`1-3`/click selection.
fn update_breach_mode_realtime(
    mut inputs: BreachRealtimeInputs,
    scan: BreachScanQueries,
    mut breach: ResMut<BreachState>,
    mut exec_writer: MessageWriter<HackExecuteRequest>,
    mut fail_writer: MessageWriter<HackFailedEvent>,
) {
    let real_dt = inputs.real_time.delta_secs();
    let extra_breach_dur = scan.mods.as_ref().map_or(0.0, |m| m.breach_duration_bonus);
    let cd_reduction = scan.mods.as_ref().map_or(0.0, |m| m.breach_cd_reduction);
    breach.cooldown_remaining = (breach.cooldown_remaining - real_dt).max(0.0);
    if let Some((_, ref mut timer)) = breach.status_banner {
        *timer -= real_dt;
        if *timer <= 0.0 {
            breach.status_banner = None;
        }
    }

    let Ok(p_tf) = inputs.player_q.single() else {
        if breach.active {
            breach.active = false;
            inputs.virt_time.set_relative_speed(1.0);
        }
        return;
    };
    let player_pos = p_tf.translation.truncate();

    let toggle_from_input = inputs.input.breach_toggle_pressed;
    inputs.input.breach_toggle_pressed = false;
    let q_hw = inputs
        .keys
        .as_ref()
        .is_some_and(|k| k.just_pressed(KeyCode::KeyQ));
    let rmb_hw = inputs
        .mouse
        .as_ref()
        .is_some_and(|m| m.just_pressed(MouseButton::Right));
    let q_pressed = q_hw || (inputs.input.external_override && toggle_from_input);
    let rmb_pressed = rmb_hw;

    if !breach.active {
        if q_pressed || rmb_pressed {
            if breach.lockout_remaining > 0.0 {
                breach.status_banner =
                    Some((HackFailReason::BossLockedOut.message().to_owned(), 1.3));
                fail_writer.write(HackFailedEvent {
                    target_pos: player_pos,
                    reason: HackFailReason::BossLockedOut,
                });
            } else if breach.cooldown_remaining <= 0.0 {
                breach.active = true;
                breach.held_via_rmb = rmb_pressed;
                breach.real_timer = 0.0;
                breach.selected_idx = 0;
                inputs
                    .virt_time
                    .set_relative_speed(tuning::BREACH_TIME_SCALE);
            }
        }
    } else {
        breach.real_timer += real_dt;
        let esc_hw = inputs
            .keys
            .as_ref()
            .is_some_and(|k| k.just_pressed(KeyCode::Escape));
        let rmb_released = breach.held_via_rmb
            && inputs
                .mouse
                .as_ref()
                .is_some_and(|m| !m.pressed(MouseButton::Right));
        if esc_hw
            || q_pressed
            || rmb_released
            || breach.real_timer >= (tuning::BREACH_MAX_REAL_DURATION + extra_breach_dur)
        {
            breach.active = false;
            breach.held_via_rmb = false;
            breach.cooldown_remaining = (tuning::BREACH_COOLDOWN - cd_reduction).max(0.5);
            inputs.virt_time.set_relative_speed(1.0);
            return;
        }
    }

    if !breach.active {
        return;
    }

    // Refresh live Breach Mode candidate list.
    let max_range = tuning::HACK_RANGE
        + scan.mods.as_ref().map_or(
            f32::from(scan.save.meta_upgrades.hack_range_tier) * 25.0,
            |m| m.hack_range_bonus,
        );
    let cost_mult = scan.mods.as_ref().map_or(1.0, |m| m.hack_cost_mult);
    let active_relays: Vec<(&SecurityCamera, Vec2)> = scan
        .sec_cams
        .iter()
        .filter(|(c, _)| c.mode.is_some())
        .map(|(c, tf)| (c, tf.translation.truncate()))
        .collect();

    let mut list = Vec::new();
    for (ent, tf, h, door_opt) in &scan.hackables {
        let pos = tf.translation.truncate();
        let door_open = door_opt.is_some_and(|d| d.is_open);
        let variants = effects::variants_for_kind(h.kind, door_open);
        let first_cost = (effects::compute_effective_cost(
            variants
                .first()
                .map_or(h.base_cost, |v| effects::cost_and_trace_for_variant(*v).0),
            scan.trace.current,
        ) * cost_mult)
            .round();
        let has_relay = effects::has_los_or_camera_relay(
            player_pos,
            pos,
            &scan.map,
            active_relays.iter().copied(),
        );
        let has_los_or_relay = has_relay.is_some();
        let in_range = player_pos.distance(pos) <= max_range || matches!(has_relay, Some(Some(_)));

        let fail_reason = if h.active_hack {
            Some(HackFailReason::AlreadyHacked)
        } else if !has_los_or_relay {
            Some(HackFailReason::NoLineOfSight)
        } else if !in_range {
            Some(HackFailReason::OutOfRange)
        } else if scan.energy.current < first_cost {
            Some(HackFailReason::InsufficientEnergy)
        } else {
            None
        };

        if player_pos.distance(pos) <= max_range * 1.45 || matches!(has_relay, Some(Some(_))) {
            list.push(BreachCandidate {
                entity: ent,
                pos,
                kind: h.kind,
                variants,
                effective_cost: first_cost,
                in_range,
                has_los_or_relay,
                already_hacked: h.active_hack,
                can_cast: fail_reason.is_none(),
                fail_reason,
            });
        }
    }

    list.sort_by(|a, b| {
        a.pos
            .distance_squared(player_pos)
            .total_cmp(&b.pos.distance_squared(player_pos))
    });
    breach.candidates = list;
    if breach.candidates.is_empty() {
        breach.selected_idx = 0;
        return;
    }
    if breach.selected_idx >= breach.candidates.len() {
        breach.selected_idx = 0;
    }

    if let (Some(keys), Some(mouse)) = (inputs.keys, inputs.mouse) {
        if keys.just_pressed(KeyCode::Tab) {
            breach.selected_idx = (breach.selected_idx + 1) % breach.candidates.len();
        }

        if let (Ok(win), Ok((cam, cam_tf))) = (inputs.windows.single(), inputs.cameras_2d.single())
            && let Some(cursor) = win.cursor_position()
            && let Ok(world_cursor) = cam.viewport_to_world_2d(cam_tf, cursor)
            && let Some((best_i, _)) = breach
                .candidates
                .iter()
                .enumerate()
                .filter(|(_, c)| c.pos.distance(world_cursor) <= 44.0)
                .min_by(|(_, a), (_, b)| {
                    a.pos
                        .distance_squared(world_cursor)
                        .total_cmp(&b.pos.distance_squared(world_cursor))
                })
        {
            breach.selected_idx = best_i;
        }

        let variant_choice = if keys.just_pressed(KeyCode::Digit1) {
            Some(0)
        } else if keys.just_pressed(KeyCode::Digit2) {
            Some(1)
        } else if keys.just_pressed(KeyCode::Digit3) {
            Some(2)
        } else if mouse.just_pressed(MouseButton::Left)
            || keys.just_pressed(KeyCode::Enter)
            || keys.just_pressed(KeyCode::KeyE)
        {
            Some(0)
        } else {
            None
        };

        if let Some(v_idx) = variant_choice
            && let Some(cand) = breach.candidates.get(breach.selected_idx)
            && let Some(&variant) = cand.variants.get(v_idx)
        {
            exec_writer.write(HackExecuteRequest {
                target: cand.entity,
                variant,
            });
        }
    }
}

/// Hacking plugin wiring Breach Mode, target execution, chain tracking, and resource pools.
pub struct HackingPlugin;

impl Plugin for HackingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EnergyPool>()
            .insert_resource(TraceMeter {
                current: 0.0,
                max: tuning::TRACE_MAX,
            })
            .init_resource::<BreachState>()
            .init_resource::<ChainTracker>()
            .add_message::<HackExecuteRequest>()
            .add_message::<HackSucceededEvent>()
            .add_message::<HackFailedEvent>()
            .add_message::<ChainReactionEvent>()
            .add_message::<OverloadDetonatedEvent>()
            .add_message::<TraceAlertEvent>()
            .add_systems(OnEnter(ActiveRun), reset_hacking_resources)
            .add_systems(OnExit(GameState::Playing), ensure_realtime_on_exit)
            .add_systems(
                Update,
                update_breach_mode_realtime
                    .run_if(in_state(GameState::Playing))
                    .before(PresentationSet::CameraVfx),
            )
            .add_systems(
                FixedUpdate,
                (
                    regen_energy_and_decay_trace,
                    effects::execute_hack_requests,
                    effects::step_hacked_enemy_effects,
                )
                    .chain()
                    .in_set(SimSet::Hacking),
            );
    }
}

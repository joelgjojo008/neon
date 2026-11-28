//! Run upgrade registry, stacking modifier computation, and card selection state (§8).

use std::collections::HashMap;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::RngExt;
use rand_chacha::ChaCha8Rng;

use crate::app::{LootRng, SimSet};
use crate::combat::{DamageEvent, DeathEvent, Faction, Health};
use crate::data::tuning;
use crate::data::upgrades::{UpgradeDef, UpgradeId, all_upgrade_defs};
use crate::enemies::Enemy;
use crate::game_state::{ActiveRun, GameState, RunConfig, RunSession};
use crate::hacking::{ChainReactionEvent, EnergyPool};
use crate::player::Player;
use crate::save::SaveData;
use crate::weapons::WeaponLoadout;

/// Accumulated run upgrades and stack counts.
#[derive(Resource, Debug, Clone, Default)]
pub struct AppliedUpgrades {
    pub counts: HashMap<UpgradeId, u32>,
    pub order: Vec<UpgradeId>,
}

impl AppliedUpgrades {
    /// Returns current stack count for `id`.
    pub fn stacks(&self, id: UpgradeId) -> u32 {
        self.counts.get(&id).copied().unwrap_or(0)
    }
}

/// Consolidated derived stat multipliers recomputed cleanly from `AppliedUpgrades` + `SaveData`.
#[derive(Resource, Debug, Clone)]
pub struct RunModifiers {
    pub weapon_damage_mult: f32,
    pub fire_rate_mult: f32,
    pub crit_chance: f32,
    pub bonus_pierce: u32,
    pub kill_explosion_dmg: f32,
    pub shield_armor_bonus_mult: f32,
    pub max_hp_bonus: f32,
    pub dash_cd_mult: f32,
    pub dash_iframe_bonus: f32,
    pub move_speed_mult: f32,
    pub near_miss_mult: f32,
    pub room_clear_heal: f32,
    pub room_start_shield: f32,
    pub hack_range_bonus: f32,
    pub hack_cost_mult: f32,
    pub hack_duration_mult: f32,
    pub trace_gain_mult: f32,
    pub breach_duration_bonus: f32,
    pub breach_cd_reduction: f32,
    pub energy_regen_bonus: f32,
    pub chain_energy_refund: f32,
    pub panel_damage_mult: f32,
    pub panel_stagger: bool,
    pub fragment_mult: f32,
    pub incoming_damage_mult: f32,
    pub healing_mult: f32,
    pub kill_heal: f32,
    pub pistol_charge_mult: f32,
    pub bonus_pellets: u32,
    pub knockback_mult: f32,
    pub smg_cool_mult: f32,
    pub slug_mode: bool,
    pub twin_lance: bool,
    pub overheat_explosion: bool,
    pub starting_energy_bonus: f32,
    pub no_shield_regen: bool,
}

impl Default for RunModifiers {
    fn default() -> Self {
        Self::from_applied(&AppliedUpgrades::default(), &SaveData::default())
    }
}

impl RunModifiers {
    /// Recomputes all bounded stacking modifiers from `AppliedUpgrades` and permanent `SaveData` meta-tiers.
    pub fn from_applied(applied: &AppliedUpgrades, save: &SaveData) -> Self {
        let s = |id: UpgradeId| applied.stacks(id) as f32;

        // Meta tiers capped gently to +10-25% total (§9)
        let meta_hp = save.meta_upgrades.max_hp_tier.min(3) as f32 * 8.0;
        let meta_energy = save.meta_upgrades.starting_energy_tier.min(3) as f32 * 10.0;
        let meta_range = save.meta_upgrades.hack_range_tier.min(3) as f32 * 25.0;
        let meta_dash_mult = (1.0 - save.meta_upgrades.dash_cd_tier.min(3) as f32 * 0.07).max(0.75);

        let weapon_damage_mult =
            1.0 + s(UpgradeId::OverclockedCapacitor) * 0.15 + s(UpgradeId::GlassDaemon) * 0.45;
        let fire_rate_mult = 1.0 + s(UpgradeId::RapidActuator) * 0.14;
        let crit_chance = (s(UpgradeId::CritKernel) * 0.12).min(0.65);
        let bonus_pierce = applied.stacks(UpgradeId::PiercingProtocol);
        let kill_explosion_dmg = s(UpgradeId::ChainDetonator) * 28.0;
        let shield_armor_bonus_mult = 1.0 + s(UpgradeId::ShieldBreaker) * 0.35;

        let max_hp_bonus =
            meta_hp + s(UpgradeId::SubdermalPlating) * 25.0 - s(UpgradeId::GlassDaemon) * 30.0;
        let dash_cd_mult = (meta_dash_mult * 0.82f32.powf(s(UpgradeId::PhaseThreading))).max(0.45);
        let dash_iframe_bonus = s(UpgradeId::PhaseThreading) * 0.04;
        let move_speed_mult = (1.0 + s(UpgradeId::KineticVector) * 0.12).min(1.65);
        let near_miss_mult = 1.0 + s(UpgradeId::KineticVector) * 0.25;
        let room_clear_heal = s(UpgradeId::NaniteSuture) * 6.0;
        let no_shield_regen = applied.stacks(UpgradeId::BloodCompiler) > 0;
        let room_start_shield = if no_shield_regen {
            0.0
        } else {
            s(UpgradeId::ReactiveBarrier) * 30.0
        };

        let hack_range_bonus = meta_range + s(UpgradeId::SignalAmplifier) * 70.0;
        let hack_cost_mult = (0.82f32.powf(s(UpgradeId::ZeroDayExploit))
            * 0.80f32.powf(s(UpgradeId::StaticOverdrive)))
        .max(0.35);
        let hack_duration_mult = 1.0 + s(UpgradeId::ExtendedOverclock) * 0.35;
        let trace_gain_mult = ((1.0 - s(UpgradeId::TraceScrubber) * 0.25).max(0.35)
            * (1.0 + s(UpgradeId::StaticOverdrive) * 0.30))
            .max(0.35);
        let breach_duration_bonus = s(UpgradeId::HyperThreading) * 0.6;
        let breach_cd_reduction =
            (s(UpgradeId::HyperThreading) * 0.4 + s(UpgradeId::SiphonCircuit) * 0.4).min(1.2);
        let energy_regen_bonus = s(UpgradeId::StaticOverdrive) * 6.0;
        let chain_energy_refund = s(UpgradeId::NeuralRecycler) * 8.0;
        let panel_damage_mult = 1.0 + s(UpgradeId::ArcConduit) * 0.40;
        let panel_stagger = applied.stacks(UpgradeId::ArcConduit) > 0;

        let fragment_mult = 1.0 + s(UpgradeId::SiphonCircuit) * 0.25;
        let incoming_damage_mult = 1.0 + s(UpgradeId::SiphonCircuit) * 0.20;
        let healing_mult = (1.0 - s(UpgradeId::BloodCompiler) * 0.25).max(0.5);
        let kill_heal = s(UpgradeId::BloodCompiler) * 2.0;

        let pistol_charge_mult = (0.75f32.powf(s(UpgradeId::PlasmaCapacitor))).max(0.45);
        let bonus_pellets = applied.stacks(UpgradeId::ShrapnelPayload) * 2;
        let knockback_mult = 1.0 + s(UpgradeId::ShrapnelPayload) * 0.25;
        let smg_cool_mult = 1.0 + s(UpgradeId::CryogenicVent) * 0.35;

        Self {
            weapon_damage_mult,
            fire_rate_mult,
            crit_chance,
            bonus_pierce,
            kill_explosion_dmg,
            shield_armor_bonus_mult,
            max_hp_bonus,
            dash_cd_mult,
            dash_iframe_bonus,
            move_speed_mult,
            near_miss_mult,
            room_clear_heal,
            room_start_shield,
            hack_range_bonus,
            hack_cost_mult,
            hack_duration_mult,
            trace_gain_mult,
            breach_duration_bonus,
            breach_cd_reduction,
            energy_regen_bonus,
            chain_energy_refund,
            panel_damage_mult,
            panel_stagger,
            fragment_mult,
            incoming_damage_mult,
            healing_mult,
            kill_heal,
            pistol_charge_mult,
            bonus_pellets,
            knockback_mult,
            smg_cool_mult,
            slug_mode: applied.stacks(UpgradeId::TungstenSlug) > 0,
            twin_lance: applied.stacks(UpgradeId::TwinLance) > 0,
            overheat_explosion: applied.stacks(UpgradeId::VolatileThermal) > 0,
            starting_energy_bonus: meta_energy,
            no_shield_regen,
        }
    }
}

/// Active upgrade card draft offered inside `GameState::UpgradeSelect`.
#[derive(Resource, Debug, Clone)]
pub struct UpgradeOfferState {
    pub choices: Vec<UpgradeId>,
    pub reroll_cost: u64,
    pub selected_idx: usize,
}

impl Default for UpgradeOfferState {
    fn default() -> Self {
        Self {
            choices: Vec::new(),
            reroll_cost: 15,
            selected_idx: 0,
        }
    }
}

/// Message requesting that the game draw `count` upgrades and open `GameState::UpgradeSelect`.
#[derive(Message, Debug, Clone)]
pub struct OpenUpgradeSelectRequest {
    pub count: usize,
}

/// Message emitted when the user or bot selects an upgrade card.
#[derive(Message, Debug, Clone)]
pub struct UpgradeChosenEvent {
    pub id: UpgradeId,
}

/// Message emitted when the user requests a card reroll during `UpgradeSelect`.
#[derive(Message, Debug, Clone, Default)]
pub struct RerollUpgradeRequest;

/// Weighted deterministic draw of `count` unique eligible upgrades from `all_upgrade_defs()`.
pub fn roll_upgrade_choices(
    rng: &mut ChaCha8Rng,
    applied: &AppliedUpgrades,
    save: &SaveData,
    count: usize,
) -> Vec<UpgradeId> {
    let mut pool: Vec<&UpgradeDef> = all_upgrade_defs()
        .iter()
        .filter(|def| {
            let under_cap = applied.stacks(def.id) < def.max_stacks as u32;
            let pool_ok = !def.pool_gated || save.unlocks.pool_expanded;
            under_cap && pool_ok
        })
        .collect();

    let mut chosen = Vec::new();
    for _ in 0..count {
        if pool.is_empty() {
            break;
        }
        let total_w: u32 = pool.iter().map(|d| d.rarity.weight()).sum();
        if total_w == 0 {
            break;
        }
        let mut pick = rng.random_range(0..total_w);
        let mut chosen_idx = 0usize;
        for (idx, def) in pool.iter().enumerate() {
            let w = def.rarity.weight();
            if pick < w {
                chosen_idx = idx;
                break;
            }
            pick -= w;
        }
        let picked = pool.swap_remove(chosen_idx);
        chosen.push(picked.id);
    }
    chosen
}

#[derive(SystemParam)]
pub struct ResetUpgradesCtx<'w, 's> {
    save: Res<'w, SaveData>,
    cfg: Res<'w, RunConfig>,
    applied: ResMut<'w, AppliedUpgrades>,
    mods: ResMut<'w, RunModifiers>,
    offer: ResMut<'w, UpgradeOfferState>,
    energy: ResMut<'w, EnergyPool>,
    player_q: Query<'w, 's, &'static mut Health, With<Player>>,
    loot_rng: ResMut<'w, LootRng>,
    open_writer: MessageWriter<'w, OpenUpgradeSelectRequest>,
}

/// Resets run upgrades and applies starting `SaveData` meta-bonuses when entering `ActiveRun`.
pub fn reset_upgrades_on_run_enter(mut ctx: ResetUpgradesCtx) {
    *ctx.applied = AppliedUpgrades::default();
    *ctx.mods = RunModifiers::from_applied(&ctx.applied, &ctx.save);
    ctx.offer.choices.clear();
    ctx.offer.selected_idx = 0;

    if let Ok(mut hp) = ctx.player_q.single_mut() {
        let target_max = (tuning::PLAYER_MAX_HP + ctx.mods.max_hp_bonus).max(20.0);
        hp.max = target_max;
        hp.current = target_max;
    }
    ctx.energy.current = (80.0 + ctx.mods.starting_energy_bonus).min(ctx.energy.max);

    if ctx.cfg.use_procgen && ctx.save.meta_upgrades.starting_upgrade_choice {
        ctx.offer.choices = roll_upgrade_choices(&mut ctx.loot_rng.0, &ctx.applied, &ctx.save, 3);
        ctx.open_writer.write(OpenUpgradeSelectRequest { count: 3 });
    }
}

/// Opens `GameState::UpgradeSelect` on request after populating weighted upgrade cards.
pub fn handle_open_upgrade_select(
    mut requests: MessageReader<OpenUpgradeSelectRequest>,
    mut loot_rng: ResMut<LootRng>,
    applied: Res<AppliedUpgrades>,
    save: Res<SaveData>,
    mut offer: ResMut<UpgradeOfferState>,
    state: Res<State<GameState>>,
    mut next_state: ResMut<NextState<GameState>>,
) {
    let mut trigger = false;
    let mut want_count = 3usize;
    for req in requests.read() {
        trigger = true;
        want_count = req.count.max(1);
    }
    if !trigger || *state.get() != GameState::Playing {
        return;
    }
    let choices = roll_upgrade_choices(&mut loot_rng.0, &applied, &save, want_count);
    if choices.is_empty() {
        return;
    }
    offer.choices = choices;
    offer.selected_idx = 0;
    next_state.set_if_different(GameState::UpgradeSelect);
}

/// Processes reroll requests during `UpgradeSelect`, deducting Fragments if affordable.
pub fn handle_reroll_request(
    mut reqs: MessageReader<RerollUpgradeRequest>,
    mut session: ResMut<RunSession>,
    mut loot_rng: ResMut<LootRng>,
    applied: Res<AppliedUpgrades>,
    save: Res<SaveData>,
    mut offer: ResMut<UpgradeOfferState>,
) {
    for _ in reqs.read() {
        if session.fragments_earned >= offer.reroll_cost {
            session.fragments_earned -= offer.reroll_cost;
            let next_choices = roll_upgrade_choices(&mut loot_rng.0, &applied, &save, 3);
            if !next_choices.is_empty() {
                offer.choices = next_choices;
                offer.selected_idx = 0;
            }
        }
    }
}

/// Applies chosen upgrade module, recomputes `RunModifiers`, syncs player & weapons, and returns to `Playing`.
pub fn handle_upgrade_chosen(
    mut events: MessageReader<UpgradeChosenEvent>,
    save: Res<SaveData>,
    mut applied: ResMut<AppliedUpgrades>,
    mut mods: ResMut<RunModifiers>,
    mut player_q: Query<(&mut Health, Option<&mut WeaponLoadout>), With<Player>>,
    mut next_state: ResMut<NextState<GameState>>,
    state: Res<State<GameState>>,
) {
    let mut picked_any = false;
    for ev in events.read() {
        let def = UpgradeDef::get(ev.id);
        let cur = applied.counts.get(&ev.id).copied().unwrap_or(0);
        if cur >= def.max_stacks as u32 {
            continue;
        }
        applied.counts.insert(ev.id, cur + 1);
        applied.order.push(ev.id);
        picked_any = true;

        *mods = RunModifiers::from_applied(&applied, &save);
        if let Ok((mut hp, loadout_opt)) = player_q.single_mut() {
            let new_max = (tuning::PLAYER_MAX_HP + mods.max_hp_bonus).max(20.0);
            hp.max = new_max;
            if ev.id == UpgradeId::SubdermalPlating {
                hp.current = (hp.current + 25.0).min(hp.max);
            } else {
                hp.current = hp.current.min(hp.max);
            }
            if mods.room_start_shield > hp.max_shield {
                hp.max_shield = mods.room_start_shield;
                hp.shield = mods.room_start_shield;
            }
            if let Some(mut loadout) = loadout_opt {
                loadout.slug_mode = mods.slug_mode;
                loadout.twin_lance = mods.twin_lance;
                loadout.overheat_explosion = mods.overheat_explosion;
            }
        }
    }
    if picked_any && *state.get() == GameState::UpgradeSelect {
        next_state.set_if_different(GameState::Playing);
    }
}

/// Executes `ChainDetonator` & `BloodCompiler` on-kill upgrade procs, plus `NeuralRecycler` chain refunds.
pub fn step_upgrade_combat_procs(
    mods: Res<RunModifiers>,
    mut deaths: MessageReader<DeathEvent>,
    mut chain_events: MessageReader<ChainReactionEvent>,
    mut energy: ResMut<EnergyPool>,
    enemies_ro: Query<(Entity, &Transform, &Health), With<Enemy>>,
    mut player_hp: Query<&mut Health, (With<Player>, Without<Enemy>)>,
    mut damage_writer: MessageWriter<DamageEvent>,
) {
    if mods.chain_energy_refund > 0.0 {
        for _ev in chain_events.read() {
            energy.current = (energy.current + mods.chain_energy_refund).min(energy.max);
        }
    } else {
        chain_events.clear();
    }

    for ev in deaths.read() {
        if ev.faction != Faction::Enemy {
            continue;
        }
        if mods.kill_heal > 0.0
            && let Ok(mut hp) = player_hp.single_mut()
            && !hp.is_dead()
        {
            hp.current = (hp.current + mods.kill_heal).min(hp.max);
        }
        if mods.kill_explosion_dmg > 0.0 {
            for (e_ent, e_tf, e_hp) in &enemies_ro {
                if e_ent != ev.entity
                    && !e_hp.is_dead()
                    && e_tf.translation.truncate().distance(ev.pos) <= 90.0
                {
                    damage_writer.write(DamageEvent {
                        target: e_ent,
                        amount: mods.kill_explosion_dmg,
                        source_pos: ev.pos,
                        knockback: 180.0,
                        is_crit: false,
                        pierce_shield: false,
                        attacker_faction: Faction::Player,
                        cause_label: "Chain Detonator",
                    });
                }
            }
        }
    }
}

/// Plugin managing run upgrades, stacking modifiers, and `UpgradeSelect` transitions.
pub struct UpgradesPlugin;

impl Plugin for UpgradesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AppliedUpgrades>()
            .init_resource::<RunModifiers>()
            .init_resource::<UpgradeOfferState>()
            .add_message::<OpenUpgradeSelectRequest>()
            .add_message::<UpgradeChosenEvent>()
            .add_message::<RerollUpgradeRequest>()
            .add_systems(
                OnEnter(ActiveRun),
                reset_upgrades_on_run_enter.after(crate::player::spawn_player_on_run_enter),
            )
            .add_systems(
                FixedUpdate,
                step_upgrade_combat_procs.in_set(SimSet::StatusCleanup),
            )
            .add_systems(
                Update,
                (
                    handle_open_upgrade_select,
                    handle_reroll_request,
                    handle_upgrade_chosen,
                ),
            );
    }
}

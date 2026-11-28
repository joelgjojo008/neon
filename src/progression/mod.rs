//! Meta progression, Data Fragments settlement, and The Cache permanent unlocks (§9).

use bevy::prelude::*;

use crate::game_state::{GameState, RunConfig, RunOutcome, RunSession};
use crate::save::{SaveData, SaveStatus, save_atomic};

/// Catalog of permanent meta-progression unlocks and tiered bonuses in The Cache (§9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MetaItemId {
    UnlockSmg,
    UnlockLance,
    UnlockPoolExpanded,
    UnlockGhostStep,
    UnlockChainLightning,
    UnlockRootAccess,
    UnlockBackdoor,
    UnlockEscalation,
    TierMaxHp,
    TierStartingEnergy,
    TierHackRange,
    TierDashCd,
    UnlockStartingChoice,
}

impl MetaItemId {
    pub const ALL: [Self; 13] = [
        Self::UnlockSmg,
        Self::UnlockLance,
        Self::UnlockPoolExpanded,
        Self::UnlockGhostStep,
        Self::UnlockChainLightning,
        Self::UnlockRootAccess,
        Self::UnlockBackdoor,
        Self::UnlockEscalation,
        Self::TierMaxHp,
        Self::TierStartingEnergy,
        Self::TierHackRange,
        Self::TierDashCd,
        Self::UnlockStartingChoice,
    ];

    /// Display name shown inside The Cache.
    pub fn name(self) -> &'static str {
        match self {
            Self::UnlockSmg => "RAPID SMG (FLUX)",
            Self::UnlockLance => "ENERGY LANCE",
            Self::UnlockPoolExpanded => "EXOTIC MODULE POOL (+4)",
            Self::UnlockGhostStep => "GHOST STEP",
            Self::UnlockChainLightning => "CHAIN LIGHTNING RELAY",
            Self::UnlockRootAccess => "ROOT ACCESS (ELITE CTRL)",
            Self::UnlockBackdoor => "BACKDOOR DAEMON",
            Self::UnlockEscalation => "ESCALATION PROTOCOL",
            Self::TierMaxHp => "REINFORCED CHASSIS (+8 HP)",
            Self::TierStartingEnergy => "AUX CAPACITOR (+10E)",
            Self::TierHackRange => "SIGNAL ARRAY (+25PX)",
            Self::TierDashCd => "PHASE COIL (-7% DASH CD)",
            Self::UnlockStartingChoice => "BOOTLOADER MODULE DRAFT",
        }
    }

    /// Short description of permanent effect.
    pub fn summary(self) -> &'static str {
        match self {
            Self::UnlockSmg => "Unlock Rapid SMG primary fire in run loadout.",
            Self::UnlockLance => "Unlock piercing anti-shield Energy Lance in loadout.",
            Self::UnlockPoolExpanded => "Add 4 Rare/Cursed high-impact modules to run drafts.",
            Self::UnlockGhostStep => "Unlock agile Breach dash persistence & stealth perks.",
            Self::UnlockChainLightning => "Arc discharges chain farther between electric nodes.",
            Self::UnlockRootAccess => "Override Elite units directly with Enemy Control.",
            Self::UnlockBackdoor => "Doors hacked open stay unlocked longer per run.",
            Self::UnlockEscalation => "Unlock +0..+3 threat tiers for bonus Data Fragments.",
            Self::TierMaxHp => "+8 starting Max Integrity per tier (up to 3 tiers).",
            Self::TierStartingEnergy => "+10 starting Breach Energy per tier (up to 3 tiers).",
            Self::TierHackRange => "+25px starting Breach Range per tier (up to 3 tiers).",
            Self::TierDashCd => "-7% Dash Cooldown per tier (up to 3 tiers).",
            Self::UnlockStartingChoice => "Draft 1 starting Upgrade Module on run start.",
        }
    }
}

/// Returns next purchase cost in Data Fragments, or `None` if maxed/already owned.
pub fn meta_item_cost(save: &SaveData, item: MetaItemId) -> Option<u64> {
    match item {
        MetaItemId::UnlockSmg => (!save.unlocks.smg_unlocked).then_some(60),
        MetaItemId::UnlockLance => (!save.unlocks.lance_unlocked).then_some(100),
        MetaItemId::UnlockPoolExpanded => (!save.unlocks.pool_expanded).then_some(110),
        MetaItemId::UnlockGhostStep => (!save.unlocks.ghost_step).then_some(75),
        MetaItemId::UnlockChainLightning => (!save.unlocks.chain_lightning).then_some(90),
        MetaItemId::UnlockRootAccess => (!save.unlocks.root_access).then_some(140),
        MetaItemId::UnlockBackdoor => (!save.unlocks.backdoor).then_some(70),
        MetaItemId::UnlockEscalation => (!save.unlocks.escalation_unlocked).then_some(80),
        MetaItemId::TierMaxHp => (save.meta_upgrades.max_hp_tier < 3)
            .then_some(50 + u64::from(save.meta_upgrades.max_hp_tier) * 45),
        MetaItemId::TierStartingEnergy => (save.meta_upgrades.starting_energy_tier < 3)
            .then_some(45 + u64::from(save.meta_upgrades.starting_energy_tier) * 40),
        MetaItemId::TierHackRange => (save.meta_upgrades.hack_range_tier < 3)
            .then_some(50 + u64::from(save.meta_upgrades.hack_range_tier) * 45),
        MetaItemId::TierDashCd => (save.meta_upgrades.dash_cd_tier < 3)
            .then_some(55 + u64::from(save.meta_upgrades.dash_cd_tier) * 45),
        MetaItemId::UnlockStartingChoice => {
            (!save.meta_upgrades.starting_upgrade_choice).then_some(130)
        }
    }
}

/// Attempts to purchase `item` from `save`, deducting Fragments atomically in memory.
pub fn try_purchase_meta_item(save: &mut SaveData, item: MetaItemId) -> Result<(), &'static str> {
    let Some(cost) = meta_item_cost(save, item) else {
        return Err("Item already at maximum tier or unlocked");
    };
    if save.fragments < cost {
        return Err("Insufficient Data Fragments");
    }
    save.fragments -= cost;
    match item {
        MetaItemId::UnlockSmg => save.unlocks.smg_unlocked = true,
        MetaItemId::UnlockLance => save.unlocks.lance_unlocked = true,
        MetaItemId::UnlockPoolExpanded => save.unlocks.pool_expanded = true,
        MetaItemId::UnlockGhostStep => save.unlocks.ghost_step = true,
        MetaItemId::UnlockChainLightning => save.unlocks.chain_lightning = true,
        MetaItemId::UnlockRootAccess => save.unlocks.root_access = true,
        MetaItemId::UnlockBackdoor => save.unlocks.backdoor = true,
        MetaItemId::UnlockEscalation => save.unlocks.escalation_unlocked = true,
        MetaItemId::TierMaxHp => save.meta_upgrades.max_hp_tier += 1,
        MetaItemId::TierStartingEnergy => save.meta_upgrades.starting_energy_tier += 1,
        MetaItemId::TierHackRange => save.meta_upgrades.hack_range_tier += 1,
        MetaItemId::TierDashCd => save.meta_upgrades.dash_cd_tier += 1,
        MetaItemId::UnlockStartingChoice => save.meta_upgrades.starting_upgrade_choice = true,
    }
    Ok(())
}

/// Commits run fragments, best progress, and lifetime telemetry into `SaveData`.
pub fn apply_run_settlement(save: &mut SaveData, session: &RunSession, cfg: &RunConfig) {
    save.fragments = save.fragments.saturating_add(session.fragments_earned);
    save.stats.runs_started = save.stats.runs_started.saturating_add(1);
    save.stats.kills = save.stats.kills.saturating_add(u64::from(session.kills));
    save.stats.hacks = save
        .stats
        .hacks
        .saturating_add(u64::from(session.hacks_performed));
    save.stats.max_chain = save.stats.max_chain.max(session.max_chain);
    save.best_progress.highest_sector = save.best_progress.highest_sector.max(session.sector);

    if matches!(session.outcome, Some(RunOutcome::Victory)) {
        save.stats.runs_won = save.stats.runs_won.saturating_add(1);
        save.best_progress.wins = save.best_progress.wins.saturating_add(1);
        save.best_progress.highest_escalation = save
            .best_progress
            .highest_escalation
            .max(cfg.escalation_level);
        save.best_progress.fastest_win_secs = Some(match save.best_progress.fastest_win_secs {
            Some(prev) => prev.min(session.elapsed_secs),
            None => session.elapsed_secs,
        });
    }
}

/// Message sent when the user buys a permanent item in The Cache.
#[derive(Message, Debug, Clone)]
pub struct MetaPurchaseRequest {
    pub item: MetaItemId,
}

fn settle_run_on_end(
    cfg: Res<RunConfig>,
    session: Res<RunSession>,
    mut save: ResMut<SaveData>,
    mut status: ResMut<SaveStatus>,
) {
    if cfg.headless_bot {
        return;
    }
    apply_run_settlement(&mut save, &session, &cfg);
    if !status.read_only_fallback
        && let Some(ref path) = status.path
        && let Err(err) = save_atomic(path, &save)
    {
        status.notice = Some(format!("Save warning: {err}"));
    }
}

fn handle_meta_purchase_requests(
    mut reqs: MessageReader<MetaPurchaseRequest>,
    mut save: ResMut<SaveData>,
    mut status: ResMut<SaveStatus>,
) {
    let mut bought = false;
    for req in reqs.read() {
        if try_purchase_meta_item(&mut save, req.item).is_ok() {
            bought = true;
        }
    }
    if bought
        && !status.read_only_fallback
        && let Some(ref path) = status.path
        && let Err(err) = save_atomic(path, &save)
    {
        status.notice = Some(format!("Save warning: {err}"));
    }
}

/// Progression plugin handling Fragment settlement and MetaShop purchases.
pub struct ProgressionPlugin;

impl Plugin for ProgressionPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<MetaPurchaseRequest>()
            .add_systems(OnEnter(GameState::GameOver), settle_run_on_end)
            .add_systems(OnEnter(GameState::Victory), settle_run_on_end)
            .add_systems(
                Update,
                handle_meta_purchase_requests.run_if(in_state(GameState::MetaShop)),
            );
    }
}

use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use neon_breach::GameplayPlugins;
use neon_breach::boss::{ArchitectEncounterState, BossCoreNode, BossPhase, TheArchitect};
use neon_breach::combat::{DamageEvent, Faction, Health};
use neon_breach::data::tuning;
use neon_breach::debug::run_headless_bot_sim;
use neon_breach::game_state::{GameState, RunConfig, RunOutcome, RunSession, hash_seed_str};
use neon_breach::hacking::{EnergyPool, HackExecuteRequest, HackVariant};
use neon_breach::player::{Player, PlayerInputState};
use neon_breach::procedural::{CardinalDir, GeneratedFacility, RoomTransitionEvent};
use neon_breach::progression::{MetaItemId, apply_run_settlement, try_purchase_meta_item};
use neon_breach::save::{
    SAVE_VERSION, SaveData, backup_path, load_or_default, parse_and_migrate_save, save_atomic,
};

fn build_campaign_app(seed_label: &str) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, GameplayPlugins))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));
    app.update();
    app.update();
    {
        let mut cfg = app.world_mut().resource_mut::<RunConfig>();
        cfg.use_procgen = true;
        cfg.seed_label = seed_label.to_owned();
        cfg.seed = hash_seed_str(seed_label);
    }
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .external_override = true;
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    for _ in 0..4 {
        app.update();
    }
    app
}

#[test]
fn architect_3_phases_core_nodes_and_20s_extraction_collapse() {
    let mut app = build_campaign_app("BOSS-TEST");
    {
        let mut fac = app.world_mut().resource_mut::<GeneratedFacility>();
        fac.current_sector_idx = 3; // Sector 4
        fac.current_room_id = 0;
    }
    app.world_mut().write_message(RoomTransitionEvent {
        target_room: 1, // BossArena
        entered_from: CardinalDir::West,
    });
    for _ in 0..5 {
        app.update();
    }

    let state = app.world().resource::<ArchitectEncounterState>().clone();
    assert!(
        state.spawned,
        "The Architect must spawn in Sector 4 BossArena"
    );
    assert_eq!(state.phase, BossPhase::Phase1Deployment);
    let boss_ent = state.boss_entity.expect("Boss entity tracked");
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<BossCoreNode>>()
            .iter(app.world())
            .count(),
        2
    );

    // Move boss to 50% HP -> Phase 2 Lockdown; hack Core Node -> 180 dmg feedback.
    {
        let mut hp = app.world_mut().get_mut::<Health>(boss_ent).unwrap();
        hp.shield = 0.0;
        hp.current = tuning::BOSS_MAX_HP * 0.50;
    }
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<ArchitectEncounterState>().phase,
        BossPhase::Phase2Lockdown
    );

    let core_ent = app
        .world_mut()
        .query_filtered::<Entity, With<BossCoreNode>>()
        .iter(app.world())
        .next()
        .unwrap();
    let core_pos = app
        .world()
        .get::<Transform>(core_ent)
        .unwrap()
        .translation
        .truncate();
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = core_pos.x - 40.0;
        p_tf.translation.y = core_pos.y;
    }
    app.world_mut().resource_mut::<EnergyPool>().current = 100.0;
    app.world_mut().write_message(HackExecuteRequest {
        target: core_ent,
        variant: HackVariant::TurretOverride,
    });
    for _ in 0..3 {
        app.update();
    }
    assert!(
        app.world().get::<Health>(boss_ent).unwrap().current < tuning::BOSS_MAX_HP * 0.50,
        "Core Node hack must deal feedback damage to The Architect"
    );

    // Push into Phase 3 Purge (<33%), then defeat boss -> triggers 20s Extraction Collapse.
    app.world_mut().get_mut::<Health>(boss_ent).unwrap().current = tuning::BOSS_MAX_HP * 0.25;
    app.update();
    assert_eq!(
        app.world().resource::<ArchitectEncounterState>().phase,
        BossPhase::Phase3Purge
    );

    app.world_mut().write_message(DamageEvent {
        target: boss_ent,
        amount: 2000.0,
        source_pos: Vec2::ZERO,
        knockback: 0.0,
        is_crit: true,
        pierce_shield: true,
        attacker_faction: Faction::Player,
        cause_label: "Test Finisher",
    });
    for _ in 0..4 {
        app.update();
    }
    assert!(app.world().resource::<RunSession>().boss_defeated);
    assert!(
        app.world()
            .resource::<RunSession>()
            .extraction_timer
            .is_some()
    );
    assert!(
        app.world_mut()
            .query::<&TheArchitect>()
            .iter(app.world())
            .count()
            == 0
    );

    // Move Player onto ExtractionNode and press [E] -> Victory!
    let extract_pos = app
        .world()
        .resource::<RunSession>()
        .objective_world_pos
        .unwrap();
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = extract_pos.x;
        p_tf.translation.y = extract_pos.y;
    }
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .interact_pressed = true;
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Victory
    );
    assert_eq!(
        app.world().resource::<RunSession>().outcome,
        Some(RunOutcome::Victory)
    );
}

#[test]
fn atomic_save_corruption_bak_recovery_and_v1_migration() {
    let dir = std::env::temp_dir().join(format!("neon_breach_save_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("save.json");

    let mut s = SaveData {
        fragments: 420,
        ..Default::default()
    };
    s.unlocks.smg_unlocked = true;
    save_atomic(&path, &s).unwrap();

    // Update second time so `.bak` contains valid 420-fragment profile, then corrupt primary.
    s.fragments = 999;
    save_atomic(&path, &s).unwrap();
    assert!(backup_path(&path).exists());
    std::fs::write(&path, "{ corrupt ::: not valid json").unwrap();

    let (recovered, notice) = load_or_default(Some(&path));
    assert_eq!(recovered.fragments, 420);
    assert!(recovered.unlocks.smg_unlocked);
    assert!(notice.is_some());

    // Legacy v1 migration check
    let legacy = r#"{"version":1,"fragments":150,"unlocks":{"lance_unlocked":true}}"#;
    let (migrated, mig_notice) = parse_and_migrate_save(legacy).unwrap();
    assert_eq!(migrated.version, SAVE_VERSION);
    assert_eq!(migrated.fragments, 150);
    assert!(migrated.unlocks.lance_unlocked);
    assert!(mig_notice.is_some());

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn meta_shop_purchases_and_settlement_accounting() {
    let mut save = SaveData::default();
    let cfg = RunConfig::default();
    let session = RunSession {
        fragments_earned: 200,
        sector: 4,
        kills: 18,
        hacks_performed: 9,
        elapsed_secs: 90.0,
        outcome: Some(RunOutcome::Victory),
        ..Default::default()
    };
    apply_run_settlement(&mut save, &session, &cfg);
    assert_eq!(save.fragments, 200);
    assert_eq!(save.best_progress.wins, 1);

    try_purchase_meta_item(&mut save, MetaItemId::UnlockSmg).unwrap();
    assert!(save.unlocks.smg_unlocked);
    assert!(try_purchase_meta_item(&mut save, MetaItemId::UnlockSmg).is_err());
    try_purchase_meta_item(&mut save, MetaItemId::TierMaxHp).unwrap();
    assert_eq!(save.meta_upgrades.max_hp_tier, 1);
}

#[test]
fn headless_bot_sim_runs_cleanly_zero_panics() {
    let report = run_headless_bot_sim(6, 1, 600);
    assert_eq!(report.runs, 6);
    assert!(report.avg_kills > 0.0 || report.avg_hacks > 0.0 || report.max_sector_reached >= 1);
}

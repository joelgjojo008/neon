use std::time::Duration;

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use neon_breach::GameplayPlugins;
use neon_breach::data::upgrades::UpgradeId;
use neon_breach::game_state::{GameState, RunConfig, RunSession, hash_seed_str};
use neon_breach::player::{Player, PlayerInputState};
use neon_breach::procedural::{
    GeneratedFacility, RoomTransitionEvent, generate_facility, validate_all_templates,
    validate_room_connectivity,
};
use neon_breach::save::SaveData;
use neon_breach::upgrades::{
    AppliedUpgrades, OpenUpgradeSelectRequest, RerollUpgradeRequest, RunModifiers,
    UpgradeChosenEvent, UpgradeOfferState,
};
use neon_breach::world::{
    TileMap, WorldObjectKind, WorldObjectSpawn, objects::spawn_world_objects_from_map,
};

fn build_procgen_app(seed_label: &str) -> App {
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
fn procgen_200_seeds_valid_deterministic_and_zero_fallback() {
    validate_all_templates().expect("All ASCII room templates must validate");

    for seed in 1u64..=200 {
        let fac = generate_facility(seed, 0);
        assert_eq!(fac.sectors.len(), 4);
        assert_eq!(
            fac.fallback_count, 0,
            "Seed {seed} unexpectedly fell back to handcrafted corridor"
        );
        for sec in &fac.sectors {
            if sec.sector <= 3 {
                assert!(
                    (6..=9).contains(&sec.rooms.len()),
                    "Sector {} size {} outside 6..=9",
                    sec.sector,
                    sec.rooms.len()
                );
            } else {
                assert_eq!(sec.rooms.len(), 2);
            }
            for room in &sec.rooms {
                assert!(
                    validate_room_connectivity(&room.map, &room.portals),
                    "Seed {seed} sector {} room {} failed connectivity",
                    sec.sector,
                    room.id
                );
            }
        }
    }

    let a = generate_facility(hash_seed_str("ARCHITECT-77"), 0);
    let b = generate_facility(hash_seed_str("ARCHITECT-77"), 0);
    let c = generate_facility(hash_seed_str("ARCHITECT-78"), 0);
    assert_eq!(a.structural_hash, b.structural_hash);
    assert_ne!(a.structural_hash, c.structural_hash);
}

#[test]
fn upgrade_stacking_caps_and_reroll_and_selection_flow() {
    let mut applied = AppliedUpgrades::default();
    applied.counts.insert(UpgradeId::ZeroDayExploit, 8);
    applied.counts.insert(UpgradeId::PhaseThreading, 6);
    applied.counts.insert(UpgradeId::GlassDaemon, 1);
    let mods = RunModifiers::from_applied(&applied, &SaveData::default());
    assert!(
        mods.hack_cost_mult >= 0.35,
        "Hack cost must keep >=35% floor"
    );
    assert!(mods.dash_cd_mult >= 0.45, "Dash CD must keep >=45% floor");
    assert!((mods.weapon_damage_mult - 1.45).abs() < 1e-4);

    let mut app = build_procgen_app("UPGRADE-TEST");
    app.world_mut()
        .resource_mut::<RunSession>()
        .fragments_earned = 40;
    app.world_mut()
        .write_message(OpenUpgradeSelectRequest { count: 3 });
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::UpgradeSelect
    );
    let initial_choices = app.world().resource::<UpgradeOfferState>().choices.clone();
    assert_eq!(initial_choices.len(), 3);

    // Reroll deducts 15 fragments.
    app.world_mut().write_message(RerollUpgradeRequest);
    app.update();
    assert_eq!(app.world().resource::<RunSession>().fragments_earned, 25);

    // Pick first offered module -> applies stack and resumes Playing.
    let pick = app.world().resource::<UpgradeOfferState>().choices[0];
    app.world_mut()
        .write_message(UpgradeChosenEvent { id: pick });
    app.update();
    app.update();
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );
    assert_eq!(app.world().resource::<AppliedUpgrades>().stacks(pick), 1);
}

#[test]
fn portal_room_transition_and_sector_gate_advance() {
    let mut app = build_procgen_app("PORTAL-TEST");
    let (target_room, dir) = {
        let fac = app.world().resource::<GeneratedFacility>();
        let portal = &fac.current_room().unwrap().portals[0];
        (portal.target_room, portal.dir.opposite())
    };
    app.world_mut().write_message(RoomTransitionEvent {
        target_room,
        entered_from: dir,
    });
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(app.world().resource::<RunSession>().room_id, target_room);
    assert!(app.world().resource::<RunSession>().rooms_visited >= 2);

    // Verify SectorGate requires Breach Key and advances sector 1 -> 2 when held.
    let p_pos = {
        let mut q = app.world_mut().query_filtered::<&Transform, With<Player>>();
        q.single(app.world()).unwrap().translation.truncate()
    };
    {
        let mut tm = app.world_mut().resource_mut::<TileMap>();
        tm.object_spawns = vec![WorldObjectSpawn {
            pos: p_pos,
            kind: WorldObjectKind::SectorGate,
        }];
    }
    app.world_mut()
        .run_system_once(spawn_world_objects_from_map)
        .ok();
    app.world_mut().resource_mut::<RunSession>().has_breach_key = true;
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .interact_pressed = true;
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(app.world().resource::<RunSession>().sector, 2);
}

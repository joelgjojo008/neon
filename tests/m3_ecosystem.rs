use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use neon_breach::GameplayPlugins;
use neon_breach::combat::{Faction, Health, Projectile};
use neon_breach::data::enemies::EnemyType;
use neon_breach::data::weapons::WeaponId;
use neon_breach::enemies::nav::compute_grid_path;
use neon_breach::enemies::{
    AiState, Blackboard, EncounterRecipe, Enemy, FsmInputs, Perception, spawn_enemy_entity,
    step_fsm_state,
};
use neon_breach::game_state::{GameState, RunConfig};
use neon_breach::hacking::EnergyPool;
use neon_breach::player::{Player, PlayerInputState};
use neon_breach::weapons::{LanceBeamEvent, WeaponLoadout};
use neon_breach::world::{TileKind, TileMap};

fn build_headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, GameplayPlugins))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));
    app.update();
    app.update();
    app.world_mut().resource_mut::<RunConfig>().use_procgen = false;
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .external_override = true;
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    step_frames(&mut app, 3);
    app
}

fn step_frames(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

#[test]
fn fsm_transition_table_contracts() {
    let base = FsmInputs {
        sees_player: false,
        has_memory: false,
        dist_to_target: 500.0,
        preferred_range: 150.0,
        state_timer: 0.0,
        windup_remaining: 0.0,
        dash_remaining: 0.0,
        cooldown_remaining: 0.0,
    };

    assert_eq!(step_fsm_state(AiState::Patrol, &base), AiState::Patrol);
    assert_eq!(
        step_fsm_state(
            AiState::Patrol,
            &FsmInputs {
                sees_player: true,
                ..base
            }
        ),
        AiState::Detect
    );
    assert_eq!(
        step_fsm_state(
            AiState::Patrol,
            &FsmInputs {
                has_memory: true,
                ..base
            }
        ),
        AiState::Investigate
    );
    assert_eq!(
        step_fsm_state(
            AiState::Detect,
            &FsmInputs {
                state_timer: 0.0,
                ..base
            }
        ),
        AiState::Chase
    );
    assert_eq!(
        step_fsm_state(
            AiState::Chase,
            &FsmInputs {
                sees_player: true,
                dist_to_target: 100.0,
                ..base
            }
        ),
        AiState::Attack
    );
    assert_eq!(step_fsm_state(AiState::Attack, &base), AiState::Recover);
    assert_eq!(step_fsm_state(AiState::Recover, &base), AiState::Patrol);
    assert_eq!(
        step_fsm_state(
            AiState::Dead,
            &FsmInputs {
                sees_player: true,
                ..base
            }
        ),
        AiState::Dead
    );
}

#[test]
fn no_omniscience_enemy_never_targets_occluded_silent_player() {
    let mut app = build_headless_app();

    // Clear existing enemies and build a full dividing wall down col 9.
    let existing: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<Enemy>>()
        .iter(app.world())
        .collect();
    for e in existing {
        app.world_mut().despawn(e);
    }
    {
        let mut map = app.world_mut().resource_mut::<TileMap>();
        for r in 1..12 {
            map.set(9, r, TileKind::Wall);
        }
    }
    let hunter_pos = app.world().resource::<TileMap>().grid_to_world(14, 6);
    let hunter = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, hunter_pos, EnemyType::Hunter)
    };
    step_frames(&mut app, 2);

    // Run 300 ticks with silent player behind the solid wall.
    for _ in 0..300 {
        app.update();
        let perc = app.world().get::<Perception>(hunter).unwrap();
        let bb = app.world().get::<Blackboard>(hunter).unwrap();
        assert!(!perc.sees_player, "Enemy must not see through solid wall");
        assert!(
            bb.target_pos.is_none(),
            "Enemy must never home toward occluded silent player"
        );
    }
}

#[test]
fn alert_propagation_has_delay_not_instant() {
    let mut app = build_headless_app();
    let existing: Vec<Entity> = app
        .world_mut()
        .query_filtered::<Entity, With<Enemy>>()
        .iter(app.world())
        .collect();
    for e in existing {
        app.world_mut().despawn(e);
    }

    let p_pos = app.world().resource::<TileMap>().player_spawn;
    // Spotter faces West toward player; Ally faces East (away from player) within 150px of Spotter.
    let spotter = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, p_pos + Vec2::new(140.0, 0.0), EnemyType::Scout)
    };
    let ally_pos = p_pos + Vec2::new(260.0, 48.0);
    let ally = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, ally_pos, EnemyType::Scout)
    };
    app.world_mut().flush();
    {
        let mut ally_enemy = app.world_mut().get_mut::<Enemy>(ally).unwrap();
        ally_enemy.facing = Vec2::X; // Facing away from player
        ally_enemy.patrol_target = ally_pos + Vec2::new(160.0, 0.0);
    }

    // Run 6 ticks (~0.1s): Spotter sees player, Ally must NOT be alerted immediately.
    step_frames(&mut app, 6);
    assert!(app.world().get::<Perception>(spotter).unwrap().sees_player);
    assert!(
        app.world()
            .get::<Blackboard>(ally)
            .unwrap()
            .target_pos
            .is_none(),
        "Alert propagation must have 0.3-0.6s delay, not instant hive-mind"
    );

    // Run 40 more ticks (~0.66s): Ally receives delayed comms alert.
    step_frames(&mut app, 40);
    assert!(
        app.world()
            .get::<Blackboard>(ally)
            .unwrap()
            .target_pos
            .is_some(),
        "Ally should receive delayed alert after 0.3-0.6s"
    );
}

#[test]
fn astar_avoids_hazards_and_invalidates_on_door_lock() {
    let mut map = TileMap::build_m1_arena();
    for c in 9..=17 {
        map.set(c, 8, TileKind::Wall);
    }
    let from = map.grid_to_world(7, 10);
    let to = map.grid_to_world(13, 10);

    let path_open = compute_grid_path(&map, from, to, false, &[]);
    assert!(path_open.is_some(), "Path through open door must exist");

    // Lock door -> path severed
    map.set(9, 9, TileKind::DoorClosed);
    map.set(9, 10, TileKind::DoorClosed);
    let path_locked = compute_grid_path(&map, from, to, false, &[]);
    assert!(
        path_locked.is_none(),
        "Path through sealed alcove must be None"
    );

    // Hazard avoidance: active electric panel cell is avoided when clear detour exists
    let open_map = TileMap::build_m1_arena();
    let p_start = open_map.grid_to_world(8, 6);
    let p_goal = open_map.grid_to_world(12, 6);
    let hazard = open_map
        .world_to_grid(open_map.grid_to_world(10, 6))
        .unwrap();
    let detour = compute_grid_path(&open_map, p_start, p_goal, false, &[hazard]).unwrap();
    for wp in detour {
        assert_ne!(open_map.world_to_grid(wp), Some(hazard));
    }
}

#[test]
fn all_4_weapons_distinct_mechanics() {
    let mut app = build_headless_app();
    let p_ent = app
        .world_mut()
        .query_filtered::<Entity, With<Player>>()
        .single(app.world())
        .unwrap();
    {
        let mut loadout = app.world_mut().get_mut::<WeaponLoadout>(p_ent).unwrap();
        loadout.unlocked = vec![
            WeaponId::PulsePistol,
            WeaponId::ScatterShotgun,
            WeaponId::RapidSmg,
            WeaponId::EnergyLance,
        ];
    }

    // 1. Scatter Shotgun fires 7 pellets
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .weapon_slot_request = Some(1);
    step_frames(&mut app, 12); // wait out 0.15s swap
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = true;
    step_frames(&mut app, 2);
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = false;
    let active_proj = app
        .world_mut()
        .query::<&Projectile>()
        .iter(app.world())
        .filter(|p| p.active && p.owner_faction == Faction::Player)
        .count();
    assert_eq!(active_proj, 7, "Shotgun must spawn 7 pellets per blast");

    // 2. Rapid SMG builds heat -> overheats -> Perfect Vent R clears lock
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .weapon_slot_request = Some(2);
    step_frames(&mut app, 12);
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = true;
    for _ in 0..180 {
        app.update();
        if app
            .world()
            .get::<WeaponLoadout>(p_ent)
            .unwrap()
            .smg_overheat_timer
            > 0.0
        {
            break;
        }
    }
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = false;
    assert!(
        app.world()
            .get::<WeaponLoadout>(p_ent)
            .unwrap()
            .smg_overheat_timer
            > 0.0,
        "Sustained SMG fire must overheat"
    );
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .reload_pressed = true;
    step_frames(&mut app, 2);
    let loadout_after_vent = app.world().get::<WeaponLoadout>(p_ent).unwrap();
    assert_eq!(loadout_after_vent.smg_overheat_timer, 0.0);
    assert!(loadout_after_vent.smg_vent_buff_timer > 0.0);

    // Clear any in-flight SMG projectiles before testing Energy Lance cleanly.
    {
        let mut pq = app.world_mut().query::<&mut Projectile>();
        for mut p in pq.iter_mut(app.world_mut()) {
            p.active = false;
        }
    }

    // 3. Energy Lance charges 0.6s, drains 12 energy, pierces line, and hits shielded Elite for +50%
    let p_pos = app
        .world()
        .get::<Transform>(p_ent)
        .unwrap()
        .translation
        .truncate();
    let elite_ent = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, p_pos + Vec2::new(120.0, 0.0), EnemyType::Elite)
    };
    step_frames(&mut app, 2);

    app.world_mut().resource_mut::<EnergyPool>().current = 50.0;
    {
        let mut inp = app.world_mut().resource_mut::<PlayerInputState>();
        inp.weapon_slot_request = Some(3);
        inp.aim_dir_override = Some(Vec2::X);
    }
    step_frames(&mut app, 12);
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = true;
    let mut lance_beams = 0usize;
    for _ in 0..60 {
        app.update();
        let mut msgs = app.world_mut().resource_mut::<Messages<LanceBeamEvent>>();
        lance_beams += msgs.drain().count();
        if lance_beams >= 1 {
            break;
        }
    }
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = false;
    step_frames(&mut app, 2);

    assert!(
        lance_beams >= 1,
        "Energy Lance must emit beam after 0.6s charge"
    );
    let elite_hp = app.world().get::<Health>(elite_ent).unwrap();
    // 80 shield + 200 HP - (70 * 1.5 = 105 dmg) -> 0 shield, 175 HP
    assert_eq!(elite_hp.shield, 0.0);
    assert!(
        (elite_hp.current - 175.0).abs() < 1.0,
        "Expected 105 anti-shield Lance damage leaving 175 HP, got {}",
        elite_hp.current
    );
}

#[test]
fn tank_frontal_armor_and_drone_crash_and_recipes() {
    let mut app = build_headless_app();
    let center = app.world().resource::<TileMap>().grid_to_world(10, 6);
    let tank = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, center, EnemyType::Tank)
    };
    step_frames(&mut app, 2);
    app.world_mut().get_mut::<Enemy>(tank).unwrap().facing = -Vec2::X; // Facing West

    // Frontal hit from West -> 70% reduced (20 -> 6 dmg)
    app.world_mut()
        .write_message(neon_breach::combat::DamageEvent {
            target: tank,
            amount: 20.0,
            source_pos: center - Vec2::new(60.0, 0.0),
            knockback: 0.0,
            is_crit: false,
            pierce_shield: false,
            attacker_faction: Faction::Player,
            cause_label: "Test Front",
        });
    step_frames(&mut app, 2);
    let after_front = app.world().get::<Health>(tank).unwrap().current;
    assert!(
        (after_front - 134.0).abs() < 0.2,
        "Expected 6 dmg front hit, HP={after_front}"
    );

    // Rear flank hit from East -> full 20 dmg
    app.world_mut()
        .write_message(neon_breach::combat::DamageEvent {
            target: tank,
            amount: 20.0,
            source_pos: center + Vec2::new(60.0, 0.0),
            knockback: 0.0,
            is_crit: false,
            pierce_shield: false,
            attacker_faction: Faction::Player,
            cause_label: "Test Flank",
        });
    step_frames(&mut app, 2);
    let after_flank = app.world().get::<Health>(tank).unwrap().current;
    assert!(
        (after_flank - 114.0).abs() < 0.2,
        "Expected 20 dmg flank hit, HP={after_flank}"
    );

    // Drone death damages nearby ground Scout
    let drone = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, center + Vec2::new(0.0, 96.0), EnemyType::Drone)
    };
    let ground_scout = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, center + Vec2::new(20.0, 96.0), EnemyType::Scout)
    };
    step_frames(&mut app, 2);
    app.world_mut()
        .write_message(neon_breach::combat::DamageEvent {
            target: drone,
            amount: 100.0,
            source_pos: center,
            knockback: 0.0,
            is_crit: false,
            pierce_shield: false,
            attacker_faction: Faction::Player,
            cause_label: "Test Kill Drone",
        });
    step_frames(&mut app, 3);
    assert!(
        app.world().get::<Health>(ground_scout).is_none(),
        "Drone crash (25 dmg) must kill adjacent 20-HP ground Scout"
    );

    // Recipe scaling check
    assert!(EncounterRecipe::Fortress.expand(12).len() >= 2);
    assert!(
        EncounterRecipe::Vanguard
            .expand(20)
            .contains(&EnemyType::Elite)
    );
}

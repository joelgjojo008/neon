use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use neon_breach::GameplayPlugins;
use neon_breach::combat::{Faction, Health, SpawnProjectileRequest};
use neon_breach::data::enemies::EnemyType;
use neon_breach::data::tuning;
use neon_breach::enemies::{Blackboard, Enemy, spawn_enemy_entity};
use neon_breach::game_state::{GameState, RunConfig};
use neon_breach::hacking::{
    BreachState, ChainKind, ChainReactionEvent, EnergyPool, HackExecuteRequest, HackFailReason,
    HackFailedEvent, HackVariant, Hackable, TraceMeter,
};
use neon_breach::player::{Player, PlayerInputState};
use neon_breach::world::TileKind;
use neon_breach::world::TileMap;
use neon_breach::world::objects::{ElectricPanel, SecurityCamera, Turret, TurretHackMode};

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
fn hack_cost_deduction_regen_pause_and_trace_firewall() {
    let mut app = build_headless_app();
    let cam_ent = app
        .world_mut()
        .query_filtered::<Entity, With<SecurityCamera>>()
        .iter(app.world())
        .next()
        .expect("camera exists");

    // Position player right next to camera with full LOS
    let cam_pos = app
        .world()
        .get::<Transform>(cam_ent)
        .unwrap()
        .translation
        .truncate();
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = cam_pos.x - 48.0;
        p_tf.translation.y = cam_pos.y - 48.0;
    }

    let before_energy = app.world().resource::<EnergyPool>().current;
    app.world_mut().write_message(HackExecuteRequest {
        target: cam_ent,
        variant: HackVariant::CameraReveal,
    });
    step_frames(&mut app, 2);

    let energy = app.world().resource::<EnergyPool>();
    assert!(
        (energy.current - (before_energy - tuning::HACK_COST_CAMERA)).abs() < 0.25,
        "Expected exact camera hack deduction while regen is paused"
    );
    assert!(energy.regen_pause > 0.8);
    assert!(app.world().resource::<TraceMeter>().current >= tuning::TRACE_COST_LOW);

    // At Trace >= 80, firewall raises hack cost by 50%
    app.world_mut().resource_mut::<TraceMeter>().current = 85.0;
    app.world_mut().resource_mut::<EnergyPool>().current = 50.0;
    let enemy_ent = app
        .world_mut()
        .query_filtered::<Entity, With<Enemy>>()
        .iter(app.world())
        .next()
        .expect("enemy exists");
    let e_pos = app
        .world()
        .get::<Transform>(enemy_ent)
        .unwrap()
        .translation
        .truncate();
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = e_pos.x - 40.0;
        p_tf.translation.y = e_pos.y;
    }

    app.world_mut().write_message(HackExecuteRequest {
        target: enemy_ent,
        variant: HackVariant::EnemyDisrupt, // base 20 -> 30 under firewall
    });
    step_frames(&mut app, 2);
    let after_fw = app.world().resource::<EnergyPool>().current;
    assert!(
        (after_fw - 20.0).abs() < 0.25,
        "Expected +50% firewalled cost (30 instead of 20), left {after_fw}"
    );
}

#[test]
fn hack_refusal_cases_spend_nothing() {
    let mut app = build_headless_app();

    let turret_ent = app
        .world_mut()
        .query_filtered::<Entity, With<Turret>>()
        .iter(app.world())
        .next()
        .expect("turret exists");
    let turret_pos = app
        .world()
        .get::<Transform>(turret_ent)
        .unwrap()
        .translation
        .truncate();

    // 1. Out of range (player at spawn (3.5, 6.5) -> turret at (14.5, 10.5) > 340 px)
    app.world_mut().resource_mut::<EnergyPool>().current = 100.0;
    app.world_mut().resource_mut::<TraceMeter>().current = 0.0;
    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverride,
    });
    step_frames(&mut app, 2);
    assert_eq!(app.world().resource::<EnergyPool>().current, 100.0);
    assert_eq!(app.world().resource::<TraceMeter>().current, 0.0);

    // 2. Insufficient energy right beside turret
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = turret_pos.x - 40.0;
        p_tf.translation.y = turret_pos.y;
    }
    app.world_mut().resource_mut::<EnergyPool>().current = 5.0;
    app.world_mut().resource_mut::<EnergyPool>().regen_pause = 5.0;
    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverride,
    });
    step_frames(&mut app, 2);
    assert_eq!(app.world().resource::<EnergyPool>().current, 5.0);
    assert_eq!(app.world().get::<Turret>(turret_ent).unwrap().mode, None);

    // 3. Boss lockout refuses all hacks without spending energy
    app.world_mut().resource_mut::<EnergyPool>().current = 100.0;
    app.world_mut()
        .resource_mut::<BreachState>()
        .lockout_remaining = 4.0;
    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverride,
    });
    step_frames(&mut app, 1);
    let mut reader = app.world_mut().resource_mut::<Messages<HackFailedEvent>>();
    let fails: Vec<_> = reader.drain().collect();
    assert!(
        fails
            .iter()
            .any(|f| f.reason == HackFailReason::BossLockedOut),
        "Expected BossLockedOut failure"
    );
    assert_eq!(app.world().resource::<EnergyPool>().current, 100.0);

    // 4. Already-hacked refusal
    app.world_mut()
        .resource_mut::<BreachState>()
        .lockout_remaining = 0.0;
    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverride,
    });
    step_frames(&mut app, 2);
    let post_hack_energy = app.world().resource::<EnergyPool>().current;
    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverclock,
    });
    step_frames(&mut app, 1);
    let mut reader2 = app.world_mut().resource_mut::<Messages<HackFailedEvent>>();
    let fails2: Vec<_> = reader2.drain().collect();
    assert!(
        fails2
            .iter()
            .any(|f| f.reason == HackFailReason::AlreadyHacked)
    );
    assert!((app.world().resource::<EnergyPool>().current - post_hack_energy).abs() < 0.1);
}

#[test]
fn camera_grants_los_free_relay_hacking() {
    let mut app = build_headless_app();
    let cam_ent = app
        .world_mut()
        .query_filtered::<Entity, With<SecurityCamera>>()
        .iter(app.world())
        .next()
        .unwrap();
    let cam_pos = app
        .world()
        .get::<Transform>(cam_ent)
        .unwrap()
        .translation
        .truncate();

    // Place a wall separating player from a test enemy, while camera has clear cone onto enemy.
    let target_pos = cam_pos + Vec2::new(64.0, -140.0);
    let wall_col = 8;
    let wall_row = 7;
    app.world_mut()
        .resource_mut::<TileMap>()
        .set(wall_col, wall_row, TileKind::Wall);
    let blocked_player_pos = app.world().resource::<TileMap>().grid_to_world(7, 7);
    let enemy_ent = {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, target_pos, EnemyType::Scout)
    };
    step_frames(&mut app, 1);

    // Put player behind wall where direct LOS to target_pos is blocked, but camera is visible.
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = blocked_player_pos.x;
        p_tf.translation.y = blocked_player_pos.y;
    }

    // Without camera relay, hacking occluded enemy fails with NoLineOfSight.
    app.world_mut().write_message(HackExecuteRequest {
        target: enemy_ent,
        variant: HackVariant::EnemyDisrupt,
    });
    step_frames(&mut app, 1);
    assert!(!app.world().get::<Hackable>(enemy_ent).unwrap().active_hack);

    // Move player near camera to hack CameraReveal, then hack occluded enemy through relay!
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = cam_pos.x - 36.0;
        p_tf.translation.y = cam_pos.y;
    }
    app.world_mut().write_message(HackExecuteRequest {
        target: cam_ent,
        variant: HackVariant::CameraReveal,
    });
    step_frames(&mut app, 2);

    // Step back behind wall and hack the occluded enemy via the camera relay!
    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = blocked_player_pos.x;
        p_tf.translation.y = blocked_player_pos.y;
    }
    app.world_mut().write_message(HackExecuteRequest {
        target: enemy_ent,
        variant: HackVariant::EnemyDisrupt,
    });
    step_frames(&mut app, 2);
    assert!(
        app.world().get::<Hackable>(enemy_ent).unwrap().active_hack,
        "Camera Reveal must act as LOS-free hack relay for targets in its cone"
    );
}

#[test]
fn turret_override_expiry_and_energy_loop_chain_2() {
    let mut app = build_headless_app();
    let turret_ent = app
        .world_mut()
        .query_filtered::<Entity, With<Turret>>()
        .iter(app.world())
        .next()
        .unwrap();
    let turret_pos = app
        .world()
        .get::<Transform>(turret_ent)
        .unwrap()
        .translation
        .truncate();

    {
        let mut p_q = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
        p_tf.translation.x = turret_pos.x - 36.0;
        p_tf.translation.y = turret_pos.y;
    }

    // Spawn a fragile Scout directly in front of the turret
    let target_pos = turret_pos + Vec2::new(-80.0, 0.0);
    {
        let mut cmds = app.world_mut().commands();
        spawn_enemy_entity(&mut cmds, target_pos, EnemyType::Scout);
    }
    step_frames(&mut app, 1);

    app.world_mut().write_message(HackExecuteRequest {
        target: turret_ent,
        variant: HackVariant::TurretOverride,
    });
    step_frames(&mut app, 2);
    assert_eq!(
        app.world().get::<Turret>(turret_ent).unwrap().mode,
        Some(TurretHackMode::Override)
    );

    let mut saw_turret_chain = false;
    for _ in 0..180 {
        app.update();
        let mut msgs = app
            .world_mut()
            .resource_mut::<Messages<ChainReactionEvent>>();
        for ev in msgs.drain() {
            if ev.kind == ChainKind::TurretEnergyLoop {
                saw_turret_chain = true;
            }
        }
        if saw_turret_chain {
            break;
        }
    }
    assert!(
        saw_turret_chain,
        "Overridden turret killing enemy must trigger TurretEnergyLoop chain"
    );

    // Advance past 8s turret override expiry -> reverts to hostile
    step_frames(&mut app, 500);
    assert_eq!(app.world().get::<Turret>(turret_ent).unwrap().mode, None);
    assert_eq!(
        app.world().get::<Turret>(turret_ent).unwrap().faction,
        Faction::Enemy
    );
}

#[test]
fn all_remaining_chain_reactions_1_3_4_5() {
    // Chain #1: OVERLOAD near an electric floor panel arcs to linked panels
    {
        let mut app = build_headless_app();
        let panel_pos = app
            .world_mut()
            .query_filtered::<&Transform, With<ElectricPanel>>()
            .iter(app.world())
            .next()
            .unwrap()
            .translation
            .truncate();
        let e1 = {
            let mut cmds = app.world_mut().commands();
            spawn_enemy_entity(&mut cmds, panel_pos + Vec2::new(8.0, 0.0), EnemyType::Scout)
        };
        step_frames(&mut app, 1);
        {
            let mut p_q = app
                .world_mut()
                .query_filtered::<&mut Transform, With<Player>>();
            let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
            p_tf.translation.x = panel_pos.x - 45.0;
            p_tf.translation.y = panel_pos.y;
        }
        app.world_mut().write_message(HackExecuteRequest {
            target: e1,
            variant: HackVariant::EnemyOverload,
        });

        let mut saw_panel_arc = false;
        for _ in 0..120 {
            app.update();
            let mut msgs = app
                .world_mut()
                .resource_mut::<Messages<ChainReactionEvent>>();
            for ev in msgs.drain() {
                if ev.kind == ChainKind::OverloadArcPanel {
                    saw_panel_arc = true;
                }
            }
            if saw_panel_arc {
                break;
            }
        }
        assert!(
            saw_panel_arc,
            "Overload near ElectricPanel must trigger OverloadArcPanel chain"
        );
    }

    // Chain #3: Controlled enemy draws nearby enemy aggro
    {
        let mut app = build_headless_app();
        let center = app.world().resource::<TileMap>().grid_to_world(10, 6);
        let ally_e = {
            let mut cmds = app.world_mut().commands();
            spawn_enemy_entity(&mut cmds, center, EnemyType::Hunter)
        };
        let bystander_e = {
            let mut cmds = app.world_mut().commands();
            spawn_enemy_entity(&mut cmds, center + Vec2::new(90.0, 0.0), EnemyType::Scout)
        };
        step_frames(&mut app, 1);
        {
            let mut p_q = app
                .world_mut()
                .query_filtered::<&mut Transform, With<Player>>();
            let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
            p_tf.translation.x = center.x - 48.0;
            p_tf.translation.y = center.y;
        }
        app.world_mut().write_message(HackExecuteRequest {
            target: ally_e,
            variant: HackVariant::EnemyControl,
        });
        step_frames(&mut app, 6);
        assert_eq!(
            app.world()
                .get::<Blackboard>(bystander_e)
                .unwrap()
                .target_entity,
            Some(ally_e),
            "Nearby enemy must swap aggro onto controlled enemy"
        );
    }

    // Chain #4: Locking a door severs path and staggers pursuing enemy
    {
        let mut app = build_headless_app();
        let map = app.world().resource::<TileMap>().clone();
        // Seal upper bulkhead completely except door (9,9..=10) by adding wall at (9,8) or placing enemy in upper corner
        // Let's seal (9,11) already wall, and place wall at (10..=17, 8) -> enclosed north-east alcove only exited via Door (9,9..=10)
        {
            let mut m = app.world_mut().resource_mut::<TileMap>();
            for c in 9..=17 {
                m.set(c, 8, TileKind::Wall);
            }
        }
        let door_ent = app
            .world_mut()
            .query_filtered::<Entity, With<neon_breach::world::objects::DoorNode>>()
            .iter(app.world())
            .next()
            .unwrap();
        let trapped_pos = map.grid_to_world(13, 10);
        let pursuer = {
            let mut cmds = app.world_mut().commands();
            spawn_enemy_entity(&mut cmds, trapped_pos, EnemyType::Scout)
        };
        step_frames(&mut app, 2);
        // Put pursuer in Chase toward player outside the alcove
        {
            let mut e_mut = app.world_mut().get_mut::<Enemy>(pursuer).unwrap();
            e_mut.state = neon_breach::enemies::AiState::Chase;
            let mut p_mut = app
                .world_mut()
                .get_mut::<neon_breach::enemies::Perception>(pursuer)
                .unwrap();
            p_mut.last_known_pos = Some(trapped_pos + Vec2::new(-180.0, 0.0));
            p_mut.memory_timer = 5.0;
        }
        let door_pos = app
            .world()
            .get::<Transform>(door_ent)
            .unwrap()
            .translation
            .truncate();
        {
            let mut p_q = app
                .world_mut()
                .query_filtered::<&mut Transform, With<Player>>();
            let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
            p_tf.translation.x = door_pos.x - 48.0;
            p_tf.translation.y = door_pos.y;
        }
        app.world_mut().write_message(HackExecuteRequest {
            target: door_ent,
            variant: HackVariant::DoorLock,
        });
        step_frames(&mut app, 2);
        assert!(
            app.world()
                .get::<neon_breach::hacking::Staggered>(pursuer)
                .is_some(),
            "Pursuing enemy cut off by locked door must become Staggered"
        );
    }

    // Chain #5: Camera Reveal + precision charged shot deals +25% bonus and triggers RevealPrecisionHit
    {
        let mut app = build_headless_app();
        let cam_ent = app
            .world_mut()
            .query_filtered::<Entity, With<SecurityCamera>>()
            .iter(app.world())
            .next()
            .unwrap();
        let cam_pos = app
            .world()
            .get::<Transform>(cam_ent)
            .unwrap()
            .translation
            .truncate();
        let enemy_pos = cam_pos + Vec2::new(40.0, -90.0);
        let target_e = {
            let mut cmds = app.world_mut().commands();
            spawn_enemy_entity(&mut cmds, enemy_pos, EnemyType::Hunter)
        };
        step_frames(&mut app, 1);
        {
            let mut p_q = app
                .world_mut()
                .query_filtered::<&mut Transform, With<Player>>();
            let mut p_tf = p_q.single_mut(app.world_mut()).unwrap();
            p_tf.translation.x = cam_pos.x - 32.0;
            p_tf.translation.y = cam_pos.y;
        }
        app.world_mut().write_message(HackExecuteRequest {
            target: cam_ent,
            variant: HackVariant::CameraReveal,
        });
        step_frames(&mut app, 3);

        // Fire a charged precision shot at the revealed target (Hunter, unarmored)
        let hp_before = app.world().get::<Health>(target_e).unwrap().current;
        app.world_mut().write_message(SpawnProjectileRequest {
            owner_faction: Faction::Player,
            pos: enemy_pos + Vec2::new(0.0, 20.0),
            vel: Vec2::new(0.0, -900.0),
            radius: 6.0,
            damage: 20.0,
            knockback: 0.0,
            pierce: 0,
            lifetime: 1.0,
            is_crit: true,
            is_charged: true,
        });
        step_frames(&mut app, 3);
        let hp_after = app.world().get::<Health>(target_e).unwrap().current;
        assert!(
            ((hp_before - hp_after) - 25.0).abs() < 0.2,
            "Expected +25% damage bonus (25 instead of 20), dealt {}",
            hp_before - hp_after
        );
    }
}

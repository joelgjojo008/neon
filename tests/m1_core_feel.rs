use std::time::Duration;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use neon_breach::GameplayPlugins;
use neon_breach::combat::{Health, Projectile, ProjectilePool};
use neon_breach::enemies::Enemy;
use neon_breach::game_state::{GameState, RunConfig};
use neon_breach::player::{Player, PlayerInputState};

fn build_headless_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, GameplayPlugins))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(
            1.0 / 60.0,
        )));
    // Settle Boot -> Menu
    app.update();
    app.update();
    app
}

fn step_frames(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
    }
}

#[test]
fn stationary_player_dies_to_enemy() {
    let mut app = build_headless_app();
    app.world_mut().resource_mut::<RunConfig>().use_procgen = false;
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .external_override = true;

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    step_frames(&mut app, 3);
    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::Playing
    );

    // Run up to 25 simulated seconds (1500 ticks) with stationary player.
    for _ in 0..1500 {
        app.update();
        if *app.world().resource::<State<GameState>>().get() == GameState::GameOver {
            break;
        }
    }

    assert_eq!(
        *app.world().resource::<State<GameState>>().get(),
        GameState::GameOver,
        "Stationary player in M1 arena must be detected and killed by Scouts"
    );
}

#[test]
fn repeated_50x_restart_no_entity_leak() {
    let mut app = build_headless_app();
    app.world_mut().resource_mut::<RunConfig>().use_procgen = false;
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .external_override = true;

    let mut post_warmup_baseline: Option<u32> = None;

    // Warm up one cycle so one-time Bevy state/message/observer entities are initialized,
    // then verify 50 consecutive restarts leak zero entities.
    for cycle in 0..51 {
        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Playing);
        step_frames(&mut app, 4);

        let player_count = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .iter(app.world())
            .count();
        let enemy_count = app
            .world_mut()
            .query_filtered::<Entity, With<Enemy>>()
            .iter(app.world())
            .count();
        assert_eq!(player_count, 1, "Expected exactly 1 player per active run");
        assert!(enemy_count >= 1, "Expected enemies spawned in active run");

        app.world_mut().resource_mut::<PlayerInputState>().fire_held = true;
        step_frames(&mut app, 3);
        app.world_mut().resource_mut::<PlayerInputState>().fire_held = false;

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::GameOver);
        step_frames(&mut app, 3);

        let remaining_players = app
            .world_mut()
            .query_filtered::<Entity, With<Player>>()
            .iter(app.world())
            .count();
        let remaining_enemies = app
            .world_mut()
            .query_filtered::<Entity, With<Enemy>>()
            .iter(app.world())
            .count();
        let remaining_hp = app
            .world_mut()
            .query_filtered::<Entity, With<Health>>()
            .iter(app.world())
            .count();
        let remaining_proj = app
            .world_mut()
            .query_filtered::<Entity, With<Projectile>>()
            .iter(app.world())
            .count();
        assert_eq!(remaining_players, 0);
        assert_eq!(remaining_enemies, 0);
        assert_eq!(remaining_hp, 0);
        assert_eq!(remaining_proj, 0);

        if let Some(base) = post_warmup_baseline {
            assert_eq!(
                app.world().entities().count_spawned(),
                base,
                "Entity leak detected on cycle {cycle} at GameOver"
            );
        }

        app.world_mut()
            .resource_mut::<NextState<GameState>>()
            .set(GameState::Menu);
        step_frames(&mut app, 2);
        let spawned_now = app.world().entities().count_spawned();
        if let Some(base) = post_warmup_baseline {
            assert_eq!(
                spawned_now, base,
                "Entity leak detected on cycle {cycle} at Menu"
            );
        } else {
            post_warmup_baseline = Some(spawned_now);
        }
    }

    assert!(app.world().resource::<ProjectilePool>().entities.is_empty());
}

#[test]
fn player_can_dash_and_kill_scout() {
    let mut app = build_headless_app();
    app.world_mut().resource_mut::<RunConfig>().use_procgen = false;
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .external_override = true;

    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Playing);
    step_frames(&mut app, 3);

    // Trigger dash east and charge-fire east toward the patrol Scout
    {
        let mut inp = app.world_mut().resource_mut::<PlayerInputState>();
        inp.move_axis = Vec2::X;
        inp.dash_pressed = true;
        inp.aim_dir_override = Some(Vec2::X);
        inp.fire_held = true;
    }
    step_frames(&mut app, 2);
    app.world_mut()
        .resource_mut::<PlayerInputState>()
        .dash_pressed = false;
    // Charge 0.5s then release charged shot (28 dmg > 20 Scout HP)
    step_frames(&mut app, 32);
    app.world_mut().resource_mut::<PlayerInputState>().fire_held = false;
    step_frames(&mut app, 60);

    let session = app
        .world()
        .resource::<neon_breach::game_state::RunSession>();
    assert!(
        session.kills >= 1,
        "Player Pulse Pistol charged shot should kill at least 1 Scout"
    );
}

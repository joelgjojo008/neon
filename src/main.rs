use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};

use neon_breach::debug::run_headless_bot_sim;
use neon_breach::game_state::{GameState, RunConfig};
use neon_breach::player::PlayerInputState;
use neon_breach::{GameplayPlugins, PresentationPlugins};

#[derive(Resource, Default)]
struct CaptureDriver {
    mode: Option<String>,
    frame: u32,
}

fn drive_visual_capture(
    mut driver: ResMut<CaptureDriver>,
    mut commands: Commands,
    mut cfg: ResMut<RunConfig>,
    mut next_state: ResMut<NextState<GameState>>,
    mut input: ResMut<PlayerInputState>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mode) = driver.mode.clone() else {
        return;
    };
    driver.frame += 1;
    match (mode.as_str(), driver.frame) {
        ("m1", 8) => {
            std::fs::create_dir_all("screenshots").ok();
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m1_menu.png"));
        }
        ("m1", 16) => {
            cfg.use_procgen = false;
            next_state.set_if_different(GameState::Playing);
        }
        ("m2", 4) => {
            cfg.use_procgen = false;
            next_state.set_if_different(GameState::Playing);
        }
        ("m1", 30) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m1_combat.png"));
        }
        ("m2", 12) => {
            input.external_override = true;
            input.move_axis = Vec2::new(1.0, 0.35).normalize();
        }
        ("m2", 26) => {
            input.move_axis = Vec2::ZERO;
            input.breach_toggle_pressed = true;
        }
        ("m2", 34) => {
            std::fs::create_dir_all("screenshots").ok();
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m2_breach.png"));
        }
        ("m6", 8) => {
            std::fs::create_dir_all("screenshots").ok();
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m6_menu.png"));
        }
        ("m6", 14) => {
            cfg.use_procgen = true;
            next_state.set_if_different(GameState::Playing);
        }
        ("m6", 28) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m6_campaign_hud.png"));
        }
        ("m6", 36) => {
            next_state.set_if_different(GameState::MetaShop);
        }
        ("m6", 44) => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m6_cache_shop.png"));
        }
        ("m1", 42) | ("m2", 48) | ("m6", 54) => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--sim") {
        let mut runs = 50usize;
        let mut seed_start = 1u64;
        for w in args.windows(2) {
            if w[0] == "--runs"
                && let Ok(v) = w[1].parse::<usize>()
            {
                runs = v;
            } else if w[0] == "--seed-start"
                && let Ok(v) = w[1].parse::<u64>()
            {
                seed_start = v;
            }
        }
        let report = run_headless_bot_sim(runs, seed_start, 2400);
        println!(
            "NEON//BREACH SIM REPORT: runs={} wins={} defeats={} max_sector={} avg_sector={:.2} avg_kills={:.1} avg_hacks={:.1} avg_elapsed={:.1}s avg_step_us={:.1} p99_step_us={:.1}",
            report.runs,
            report.victories,
            report.defeats,
            report.max_sector_reached,
            report.avg_sector,
            report.avg_kills,
            report.avg_hacks,
            report.avg_elapsed_s,
            report.avg_step_us,
            report.p99_step_us,
        );
        return;
    }

    let capture_mode = if args.iter().any(|a| a == "--capture-m1") {
        Some("m1".to_owned())
    } else if args.iter().any(|a| a == "--capture-m2") {
        Some("m2".to_owned())
    } else if args.iter().any(|a| a == "--capture-m6") {
        Some("m6".to_owned())
    } else {
        None
    };

    let mut app = App::new();
    app.add_plugins((
        DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "NEON//BREACH".into(),
                resolution: (1280, 720).into(),
                ..default()
            }),
            ..default()
        }),
        GameplayPlugins,
        PresentationPlugins,
    ))
    .insert_resource(CaptureDriver {
        mode: capture_mode,
        frame: 0,
    })
    .add_systems(Update, drive_visual_capture);
    app.run();
}

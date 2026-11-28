use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};

use neon_breach::game_state::GameState;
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
        ("m1", 16) | ("m2", 4) => {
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
        ("m1", 42) | ("m2", 48) => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn main() {
    let capture_mode = if std::env::args().any(|a| a == "--capture-m1") {
        Some("m1".to_owned())
    } else if std::env::args().any(|a| a == "--capture-m2") {
        Some("m2".to_owned())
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

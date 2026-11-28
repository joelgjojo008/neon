use bevy::app::AppExit;
use bevy::prelude::*;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};

use neon_breach::game_state::GameState;
use neon_breach::{GameplayPlugins, PresentationPlugins};

#[derive(Resource, Default)]
struct CaptureDriver {
    active: bool,
    frame: u32,
}

fn drive_visual_capture(
    mut driver: ResMut<CaptureDriver>,
    mut commands: Commands,
    mut next_state: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
) {
    if !driver.active {
        return;
    }
    driver.frame += 1;
    match driver.frame {
        8 => {
            std::fs::create_dir_all("screenshots").ok();
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m1_menu.png"));
        }
        16 => {
            next_state.set_if_different(GameState::Playing);
        }
        30 => {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk("screenshots/m1_combat.png"));
        }
        42 => {
            exit.write(AppExit::Success);
        }
        _ => {}
    }
}

fn main() {
    let capture_m1 = std::env::args().any(|a| a == "--capture-m1");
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
        active: capture_m1,
        frame: 0,
    })
    .add_systems(Update, drive_visual_capture);
    app.run();
}

use bevy::app::AppExit;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button as UiButton};

use crate::app::{CosmeticRng, PresentationSet};
use crate::audio::{AudioBank, play_sfx};
use crate::combat::Health;
use crate::data::palette::Palette;
use crate::data::tuning;
use crate::data::weapons::WeaponSpec;
use crate::effects::CameraTrauma;
use crate::game_state::{ActiveRun, GameState, RunConfig, RunSession};
use crate::hacking::{EnergyPool, TraceMeter};
use crate::player::{DashState, Player};
use crate::save::SaveData;
use crate::weapons::WeaponLoadout;

#[derive(Component, Clone, Copy)]
enum HudLabel {
    Hp,
    Energy,
    Weapon,
    Dash,
    Objective,
    Seed,
}

#[derive(Component, Clone, Copy)]
enum HudBar {
    Hp,
    Energy,
    Charge,
}

#[derive(Component)]
struct DamageVignette;

#[derive(Component)]
struct ButtonStyle {
    normal_bg: Color,
    hover_bg: Color,
    normal_border: Color,
    hover_border: Color,
}

fn spawn_styled_button(
    parent: &mut ChildSpawnerCommands,
    label: &str,
    accent: Color,
    width: f32,
) -> Entity {
    let normal_bg = Palette::BG_PANEL;
    let hover_bg = Color::srgb(0.08, 0.11, 0.17);
    let mut ec = parent.spawn((
        UiButton,
        Hovered::default(),
        ButtonStyle {
            normal_bg,
            hover_bg,
            normal_border: Color::srgba(
                accent.to_srgba().red,
                accent.to_srgba().green,
                accent.to_srgba().blue,
                0.65,
            ),
            hover_border: accent,
        },
        Node {
            width: Val::Px(width),
            height: Val::Px(46.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.0)),
            border_radius: BorderRadius::all(Val::Px(4.0)),
            margin: UiRect::vertical(Val::Px(6.0)),
            ..default()
        },
        BackgroundColor(normal_bg),
        BorderColor::all(accent),
    ));
    ec.with_children(|btn| {
        btn.spawn((
            Text::new(label),
            TextFont::from_font_size(FontSize::Px(18.0)),
            TextColor(Palette::TEXT_PRIMARY),
        ));
    });
    ec.id()
}

fn setup_menu_ui(mut commands: Commands, cfg: Res<RunConfig>) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.024, 0.039, 0.92)),
            DespawnOnExit(GameState::Menu),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("NEON//BREACH"),
                TextFont::from_font_size(FontSize::Px(56.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(8.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new("JACK IN. TURN THE FACILITY AGAINST ITSELF."),
                TextFont::from_font_size(FontSize::Px(16.0)),
                TextColor(Palette::TEXT_MUTED),
                Node {
                    margin: UiRect::bottom(Val::Px(28.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(format!("SEED: {}", cfg.seed_label)),
                TextFont::from_font_size(FontSize::Px(14.0)),
                TextColor(Palette::VIOLET),
                Node {
                    margin: UiRect::bottom(Val::Px(20.0)),
                    ..default()
                },
            ));

            let start_btn = spawn_styled_button(root, "JACK IN [ENTER]", Palette::CYAN, 260.0);
            let quit_btn = spawn_styled_button(root, "DISCONNECT [ESC]", Palette::MAGENTA, 260.0);

            root.commands().entity(start_btn).observe(
                |_: On<Activate>,
                 mut next: ResMut<NextState<GameState>>,
                 mut commands: Commands,
                 bank: Option<Res<AudioBank>>,
                 save: Res<SaveData>,
                 mut rng: ResMut<CosmeticRng>| {
                    if let Some(bank) = bank {
                        play_sfx(&mut commands, &bank.ui_click, &save, &mut rng, 0.6);
                    }
                    next.set_if_different(GameState::Playing);
                },
            );
            root.commands().entity(quit_btn).observe(
                |_: On<Activate>, mut exit: MessageWriter<AppExit>| {
                    exit.write(AppExit::Success);
                },
            );
        });
}

fn handle_menu_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut next: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(keys) = keys else {
        return;
    };
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Space) {
        next.set_if_different(GameState::Playing);
    } else if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

fn setup_hud_ui(mut commands: Commands, session: Res<RunSession>) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::all(Val::Px(16.0)),
                ..default()
            },
            Pickable::IGNORE,
            DespawnOnExit(ActiveRun),
        ))
        .with_children(|root| {
            // Top bar: Vitals left, Objective center, Seed right.
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexStart,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|top| {
                // Vitals Panel
                top.spawn((
                    Node {
                        width: Val::Px(260.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                    BorderColor::all(Palette::WALL_EDGE),
                    Pickable::IGNORE,
                ))
                .with_children(|panel| {
                    panel.spawn((
                        HudLabel::Hp,
                        Text::new("INTEGRITY 100 / 100"),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::TEXT_PRIMARY),
                    ));
                    panel
                        .spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(10.0),
                                margin: UiRect::vertical(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(Palette::BG_VOID),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                HudBar::Hp,
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Palette::CYAN),
                            ));
                        });

                    panel.spawn((
                        HudLabel::Energy,
                        Text::new("ENERGY 100 / 100"),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::VIOLET),
                    ));
                    panel
                        .spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(8.0),
                                margin: UiRect::top(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(Palette::BG_VOID),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                HudBar::Energy,
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Palette::VIOLET),
                            ));
                        });
                });

                // Objective Banner
                top.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                    BorderColor::all(Palette::CYAN_DIM),
                    Pickable::IGNORE,
                ))
                .with_children(|obj| {
                    obj.spawn((
                        HudLabel::Objective,
                        Text::new(session.objective_text.clone()),
                        TextFont::from_font_size(FontSize::Px(14.0)),
                        TextColor(Palette::CYAN),
                    ));
                });

                // Seed & Sector badge
                top.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                    BorderColor::all(Palette::WALL_EDGE),
                    Pickable::IGNORE,
                ))
                .with_children(|meta| {
                    meta.spawn((
                        HudLabel::Seed,
                        Text::new(format!("SEC {} // {}", session.sector, session.seed_label)),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::TEXT_MUTED),
                    ));
                });
            });

            // Bottom bar: Weapon + Charge + Dash CD
            root.spawn((
                Node {
                    width: Val::Percent(100.0),
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::FlexEnd,
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .with_children(|bot| {
                bot.spawn((
                    Node {
                        width: Val::Px(260.0),
                        flex_direction: FlexDirection::Column,
                        padding: UiRect::all(Val::Px(10.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                    BorderColor::all(Palette::WALL_EDGE),
                ))
                .with_children(|wpanel| {
                    wpanel.spawn((
                        HudLabel::Weapon,
                        Text::new("PULSE PISTOL"),
                        TextFont::from_font_size(FontSize::Px(14.0)),
                        TextColor(Palette::CYAN),
                    ));
                    wpanel
                        .spawn((
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(6.0),
                                margin: UiRect::top(Val::Px(6.0)),
                                ..default()
                            },
                            BackgroundColor(Palette::BG_VOID),
                        ))
                        .with_children(|track| {
                            track.spawn((
                                HudBar::Charge,
                                Node {
                                    width: Val::Percent(0.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Palette::ORANGE),
                            ));
                        });
                });

                bot.spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(12.0), Val::Px(8.0)),
                        border: UiRect::all(Val::Px(1.5)),
                        border_radius: BorderRadius::all(Val::Px(4.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                    BorderColor::all(Palette::WALL_EDGE),
                ))
                .with_children(|dash_box| {
                    dash_box.spawn((
                        HudLabel::Dash,
                        Text::new("DASH READY [SPACE]"),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::CYAN),
                    ));
                });
            });
        });

    // Edge damage flash overlay
    commands.spawn((
        DamageVignette,
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            border: UiRect::all(Val::Px(6.0)),
            ..default()
        },
        BorderColor::all(Color::NONE),
        Pickable::IGNORE,
        DespawnOnExit(ActiveRun),
    ));
}

use bevy::ecs::system::SystemParam;

#[derive(SystemParam)]
struct HudStateRead<'w, 's> {
    player_q: Query<'w, 's, (&'static Health, &'static DashState, Option<&'static WeaponLoadout>), With<Player>>,
    energy: Res<'w, EnergyPool>,
    trace: Res<'w, TraceMeter>,
    session: Res<'w, RunSession>,
    trauma: Res<'w, CameraTrauma>,
}

fn sync_hud_ui(
    state: HudStateRead,
    mut bars: Query<(&HudBar, &mut Node)>,
    mut labels: Query<(&HudLabel, &mut Text)>,
    mut dmg_border: Query<&mut BorderColor, With<DamageVignette>>,
) {
    let mut hp_pct = 0.0f32;
    let mut hp_str = String::new();
    let mut dash_str = String::new();
    let mut weapon_str = String::new();
    let mut charge_pct = 0.0f32;

    if let Ok((hp, dash, loadout)) = state.player_q.single() {
        hp_pct = (hp.current / hp.max.max(1.0) * 100.0).clamp(0.0, 100.0);
        hp_str = format!("INTEGRITY {:.0} / {:.0}", hp.current.ceil(), hp.max);
        dash_str = if dash.cooldown_remaining <= 0.01 {
            "DASH READY [SPACE]".to_owned()
        } else {
            format!("DASH CD {:.1}s", dash.cooldown_remaining)
        };
        if let Some(loadout) = loadout {
            weapon_str = WeaponSpec::get(loadout.active_weapon()).name.to_owned();
            charge_pct = loadout.charge_ratio() * 100.0;
        }
    }

    let en_pct = (state.energy.current / state.energy.max.max(1.0) * 100.0).clamp(0.0, 100.0);
    for (bar, mut node) in &mut bars {
        match bar {
            HudBar::Hp => node.width = Val::Percent(hp_pct),
            HudBar::Energy => node.width = Val::Percent(en_pct),
            HudBar::Charge => node.width = Val::Percent(charge_pct),
        }
    }

    for (label, mut text) in &mut labels {
        match label {
            HudLabel::Hp if !hp_str.is_empty() => text.0 = hp_str.clone(),
            HudLabel::Energy => {
                text.0 = format!(
                    "ENERGY {:.0} / {:.0}  |  TRACE {:.0}%",
                    state.energy.current, state.energy.max, state.trace.current
                );
            }
            HudLabel::Weapon if !weapon_str.is_empty() => text.0 = weapon_str.clone(),
            HudLabel::Dash if !dash_str.is_empty() => text.0 = dash_str.clone(),
            HudLabel::Objective => text.0 = state.session.objective_text.clone(),
            HudLabel::Seed => {
                text.0 = format!(
                    "SEC {} // {} // KILLS {}",
                    state.session.sector, state.session.seed_label, state.session.kills
                );
            }
            _ => {}
        }
    }

    if let Ok(mut border) = dmg_border.single_mut() {
        let alpha = (state.trauma.damage_flash_timer / 0.35).clamp(0.0, 1.0) * 0.75;
        *border = BorderColor::all(if alpha > 0.01 {
            Color::srgba(1.0, 0.32, 0.12, alpha)
        } else {
            Color::NONE
        });
    }
}

fn setup_pause_ui(mut commands: Commands) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.02, 0.024, 0.039, 0.78)),
            DespawnOnExit(GameState::Paused),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("LINK SUSPENDED"),
                TextFont::from_font_size(FontSize::Px(36.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(22.0)),
                    ..default()
                },
            ));
            let resume_btn = spawn_styled_button(root, "RESUME [ESC]", Palette::CYAN, 250.0);
            let restart_btn = spawn_styled_button(root, "REBOOT RUN [R]", Palette::ORANGE, 250.0);
            let menu_btn = spawn_styled_button(root, "DISCONNECT [Q]", Palette::MAGENTA, 250.0);

            root.commands()
                .entity(resume_btn)
                .observe(|_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Playing);
                });
            root.commands()
                .entity(restart_btn)
                .observe(|_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Loading);
                });
            root.commands()
                .entity(menu_btn)
                .observe(|_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                });
        });
}

fn setup_gameover_ui(mut commands: Commands, session: Res<RunSession>) {
    let cause = session
        .cause_of_death
        .as_deref()
        .unwrap_or("SIGNAL TERMINATED");
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.015, 0.03, 0.88)),
            DespawnOnExit(GameState::GameOver),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("CONNECTION SEVERED"),
                TextFont::from_font_size(FontSize::Px(42.0)),
                TextColor(Palette::MAGENTA),
                Node {
                    margin: UiRect::bottom(Val::Px(12.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(format!("CAUSE: {cause}")),
                TextFont::from_font_size(FontSize::Px(16.0)),
                TextColor(Palette::ORANGE),
                Node {
                    margin: UiRect::bottom(Val::Px(16.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(format!(
                    "SEED: {}  |  KILLS: {}  |  TIME: {:.1}s  |  FRAGMENTS: +{}",
                    session.seed_label, session.kills, session.elapsed_secs, session.fragments_earned
                )),
                TextFont::from_font_size(FontSize::Px(15.0)),
                TextColor(Palette::TEXT_PRIMARY),
                Node {
                    margin: UiRect::bottom(Val::Px(24.0)),
                    ..default()
                },
            ));

            let retry_btn = spawn_styled_button(root, "ONE MORE RUN [R / ENTER]", Palette::CYAN, 290.0);
            let menu_btn = spawn_styled_button(root, "MAIN TERMINAL [ESC]", Palette::MAGENTA, 290.0);

            root.commands()
                .entity(retry_btn)
                .observe(|_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Playing);
                });
            root.commands()
                .entity(menu_btn)
                .observe(|_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                });
        });
}

type HoverButtonTuple<'a> = (
    &'a ButtonStyle,
    &'a Hovered,
    Has<Pressed>,
    &'a mut BackgroundColor,
    &'a mut BorderColor,
);

fn update_button_hover_styles(mut buttons: Query<HoverButtonTuple, With<UiButton>>) {
    for (style, hovered, pressed, mut bg, mut border) in &mut buttons {
        if pressed || hovered.0 {
            bg.0 = style.hover_bg;
            *border = BorderColor::all(style.hover_border);
        } else {
            bg.0 = style.normal_bg;
            *border = BorderColor::all(style.normal_border);
        }
    }
}

/// UI plugin handling menus, HUD, pause, and death screens.
pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        let _ = tuning::PLAYER_MAX_HP;
        app.add_systems(OnEnter(GameState::Menu), setup_menu_ui)
            .add_systems(OnEnter(ActiveRun), setup_hud_ui)
            .add_systems(OnEnter(GameState::Paused), setup_pause_ui)
            .add_systems(OnEnter(GameState::GameOver), setup_gameover_ui)
            .add_systems(
                Update,
                (
                    handle_menu_keys.run_if(in_state(GameState::Menu)),
                    sync_hud_ui.run_if(in_state(GameState::Playing)),
                    update_button_hover_styles,
                )
                    .in_set(PresentationSet::UiSync),
            );
    }
}

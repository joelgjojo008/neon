use bevy::app::AppExit;
use bevy::ecs::system::SystemParam;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::ui::Pressed;
use bevy::ui_widgets::{Activate, Button as UiButton};

use crate::app::{CosmeticRng, PresentationSet};
use crate::audio::{AudioBank, play_sfx};
use crate::boss::ArchitectEncounterState;
use crate::combat::Health;
use crate::data::palette::Palette;
use crate::data::tuning;
use crate::data::upgrades::{Rarity, UpgradeDef};
use crate::data::weapons::WeaponSpec;
use crate::effects::CameraTrauma;
use crate::game_state::{ActiveRun, GameState, RunConfig, RunOutcome, RunSession, hash_seed_str};
use crate::hacking::{BreachState, ChainReactionEvent, ChainTracker, EnergyPool, TraceMeter};
use crate::player::{DashState, Player};
use crate::procedural::{GeneratedFacility, RoomType};
use crate::progression::{MetaItemId, MetaPurchaseRequest, meta_item_cost};
use crate::save::{RebindKey, SaveData, SaveStatus, save_atomic};
use crate::upgrades::{
    AppliedUpgrades, RerollUpgradeRequest, UpgradeChosenEvent, UpgradeOfferState,
};
use crate::weapons::WeaponLoadout;
use crate::world::objects::{ExtractionNode, RepairStation, SectorGateNode, ShopTerminal};

#[derive(Component, Clone, Copy)]
enum HudLabel {
    Hp,
    Energy,
    Weapon,
    Dash,
    Objective,
    Seed,
    Chain,
    BreachStatus,
    Tutorial,
    BreachTitle,
    BreachOptions,
}

#[derive(Component)]
struct MenuSeedLabel;

#[derive(Component)]
struct MenuModeLabel;

#[derive(Component, Clone, Copy)]
struct MinimapCell(usize);

#[derive(Component)]
struct UpgradeOverlayRoot;

#[derive(Component, Clone, Copy)]
enum HudBar {
    Hp,
    Energy,
    Charge,
    BreachTime,
}

#[derive(Component)]
struct DamageVignette;

#[derive(Component)]
struct BreachOverlayRoot;

#[derive(Resource, Default)]
struct HudBannerState {
    chain_text: String,
    chain_timer: f32,
}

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
            BackgroundColor(Color::srgba(0.02, 0.024, 0.039, 0.72)),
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
                MenuSeedLabel,
                Text::new(format!("SEED [TYPE TO EDIT]: {}", cfg.seed_label)),
                TextFont::from_font_size(FontSize::Px(15.0)),
                TextColor(Palette::VIOLET),
                Node {
                    margin: UiRect::bottom(Val::Px(8.0)),
                    ..default()
                },
            ));
            root.spawn((
                MenuModeLabel,
                Text::new(if cfg.use_procgen {
                    "MODE [M]: SECTOR CAMPAIGN (4 SECTORS + BOSS)"
                } else {
                    "MODE [M]: SANDBOX ARENA"
                }),
                TextFont::from_font_size(FontSize::Px(13.0)),
                TextColor(Palette::TEXT_MUTED),
                Node {
                    margin: UiRect::bottom(Val::Px(18.0)),
                    ..default()
                },
            ));

            let start_btn = spawn_styled_button(root, "JACK IN [ENTER]", Palette::CYAN, 270.0);
            let cache_btn = spawn_styled_button(root, "THE CACHE [F1]", Palette::ORANGE, 270.0);
            let settings_btn =
                spawn_styled_button(root, "SETTINGS [F2]", Palette::TEXT_MUTED, 270.0);
            let mode_btn = spawn_styled_button(root, "TOGGLE MODE [TAB]", Palette::VIOLET, 270.0);
            let quit_btn = spawn_styled_button(root, "DISCONNECT [ESC]", Palette::MAGENTA, 270.0);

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
            root.commands().entity(cache_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::MetaShop);
                },
            );
            root.commands().entity(settings_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Settings);
                },
            );
            root.commands().entity(mode_btn).observe(
                |_: On<Activate>, mut cfg: ResMut<RunConfig>| {
                    cfg.use_procgen = !cfg.use_procgen;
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
    mut cfg: ResMut<RunConfig>,
    mut seed_q: Query<&mut Text, (With<MenuSeedLabel>, Without<MenuModeLabel>)>,
    mut mode_q: Query<&mut Text, (With<MenuModeLabel>, Without<MenuSeedLabel>)>,
    mut next: ResMut<NextState<GameState>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(keys) = keys else {
        return;
    };
    if keys.just_pressed(KeyCode::Enter) {
        next.set_if_different(GameState::Playing);
    } else if keys.just_pressed(KeyCode::F1) {
        next.set_if_different(GameState::MetaShop);
    } else if keys.just_pressed(KeyCode::F2) {
        next.set_if_different(GameState::Settings);
    } else if keys.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    } else if keys.just_pressed(KeyCode::Tab) {
        cfg.use_procgen = !cfg.use_procgen;
    } else {
        // Live alphanumeric seed input (`A-Z`, `0-9`, `-`, `Backspace`).
        if keys.just_pressed(KeyCode::Backspace) && !cfg.seed_label.is_empty() {
            cfg.seed_label.pop();
        } else {
            let map_key = [
                (KeyCode::Digit0, '0'),
                (KeyCode::Digit1, '1'),
                (KeyCode::Digit2, '2'),
                (KeyCode::Digit3, '3'),
                (KeyCode::Digit4, '4'),
                (KeyCode::Digit5, '5'),
                (KeyCode::Digit6, '6'),
                (KeyCode::Digit7, '7'),
                (KeyCode::Digit8, '8'),
                (KeyCode::Digit9, '9'),
                (KeyCode::Minus, '-'),
                (KeyCode::KeyA, 'A'),
                (KeyCode::KeyB, 'B'),
                (KeyCode::KeyC, 'C'),
                (KeyCode::KeyD, 'D'),
                (KeyCode::KeyE, 'E'),
                (KeyCode::KeyF, 'F'),
                (KeyCode::KeyG, 'G'),
                (KeyCode::KeyH, 'H'),
                (KeyCode::KeyI, 'I'),
                (KeyCode::KeyJ, 'J'),
                (KeyCode::KeyK, 'K'),
                (KeyCode::KeyL, 'L'),
                (KeyCode::KeyM, 'M'),
                (KeyCode::KeyN, 'N'),
                (KeyCode::KeyO, 'O'),
                (KeyCode::KeyP, 'P'),
                (KeyCode::KeyQ, 'Q'),
                (KeyCode::KeyR, 'R'),
                (KeyCode::KeyS, 'S'),
                (KeyCode::KeyT, 'T'),
                (KeyCode::KeyU, 'U'),
                (KeyCode::KeyV, 'V'),
                (KeyCode::KeyW, 'W'),
                (KeyCode::KeyX, 'X'),
                (KeyCode::KeyY, 'Y'),
                (KeyCode::KeyZ, 'Z'),
            ];
            for (kc, ch) in map_key {
                if keys.just_pressed(kc) && cfg.seed_label.len() < 16 {
                    cfg.seed_label.push(ch);
                }
            }
        }
        cfg.seed = hash_seed_str(&cfg.seed_label);
    }

    if let Ok(mut t) = seed_q.single_mut() {
        let shown = if cfg.seed_label.is_empty() {
            "_"
        } else {
            cfg.seed_label.as_str()
        };
        t.0 = format!("SEED [TYPE TO EDIT]: {} ({:#X})", shown, cfg.seed & 0xFFFF);
    }
    if let Ok(mut m) = mode_q.single_mut() {
        m.0 = if cfg.use_procgen {
            "MODE [M]: SECTOR CAMPAIGN (4 SECTORS + BOSS)".to_owned()
        } else {
            "MODE [M]: SANDBOX ARENA".to_owned()
        };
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
                        width: Val::Px(285.0),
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
                        Text::new("ENERGY 80 / 100  |  TRACE 0%"),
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
                                    width: Val::Percent(80.0),
                                    height: Val::Percent(100.0),
                                    ..default()
                                },
                                BackgroundColor(Palette::VIOLET),
                            ));
                        });
                });

                // Center Objective + Chain Callout + Breach Status
                top.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    Pickable::IGNORE,
                ))
                .with_children(|center| {
                    center
                        .spawn((
                            Node {
                                padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)),
                                border: UiRect::all(Val::Px(1.5)),
                                border_radius: BorderRadius::all(Val::Px(4.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.85)),
                            BorderColor::all(Palette::CYAN_DIM),
                        ))
                        .with_children(|obj| {
                            obj.spawn((
                                HudLabel::Objective,
                                Text::new(session.objective_text.clone()),
                                TextFont::from_font_size(FontSize::Px(14.0)),
                                TextColor(Palette::CYAN),
                            ));
                        });
                    center.spawn((
                        HudLabel::Chain,
                        Text::new(""),
                        TextFont::from_font_size(FontSize::Px(16.0)),
                        TextColor(Palette::ORANGE),
                        Node {
                            margin: UiRect::top(Val::Px(6.0)),
                            ..default()
                        },
                    ));
                    center.spawn((
                        HudLabel::BreachStatus,
                        Text::new(""),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::CYAN),
                        Node {
                            margin: UiRect::top(Val::Px(2.0)),
                            ..default()
                        },
                    ));
                    center.spawn((
                        HudLabel::Tutorial,
                        Text::new(""),
                        TextFont::from_font_size(FontSize::Px(12.0)),
                        TextColor(Palette::TEXT_MUTED),
                        Node {
                            margin: UiRect::top(Val::Px(4.0)),
                            ..default()
                        },
                    ));
                });

                // Seed, Sector badge, & Minimap panel
                top.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        align_items: AlignItems::FlexEnd,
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
                        TextFont::from_font_size(FontSize::Px(12.5)),
                        TextColor(Palette::TEXT_MUTED),
                    ));
                    meta.spawn((
                        Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(3.0),
                            margin: UiRect::top(Val::Px(5.0)),
                            ..default()
                        },
                        Pickable::IGNORE,
                    ))
                    .with_children(|mm| {
                        for idx in 0..9 {
                            mm.spawn((
                                MinimapCell(idx),
                                Node {
                                    width: Val::Px(12.0),
                                    height: Val::Px(12.0),
                                    border: UiRect::all(Val::Px(1.0)),
                                    border_radius: BorderRadius::all(Val::Px(2.0)),
                                    ..default()
                                },
                                BackgroundColor(Color::NONE),
                                BorderColor::all(Color::NONE),
                            ));
                        }
                    });
                });
            });

            // Bottom bar: Weapon + Charge & Breach + Dash CD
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
                        Text::new("BREACH [Q/RMB] | DASH [SPACE]"),
                        TextFont::from_font_size(FontSize::Px(13.0)),
                        TextColor(Palette::CYAN),
                    ));
                });
            });
        });

    // Breach Mode HUD overlay (vignette + target lock-on card)
    commands
        .spawn((
            BreachOverlayRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                justify_content: JustifyContent::FlexEnd,
                align_items: AlignItems::FlexEnd,
                padding: UiRect::all(Val::Px(20.0)),
                border: UiRect::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.035, 0.08, 0.34)),
            BorderColor::all(Palette::CYAN_DIM),
            Visibility::Hidden,
            Pickable::IGNORE,
            DespawnOnExit(ActiveRun),
        ))
        .with_children(|ov| {
            ov.spawn((
                Node {
                    width: Val::Px(420.0),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(Val::Px(12.0)),
                    margin: UiRect::bottom(Val::Px(64.0)),
                    border: UiRect::all(Val::Px(2.0)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.043, 0.051, 0.078, 0.94)),
                BorderColor::all(Palette::CYAN),
            ))
            .with_children(|card| {
                card.spawn((
                    HudLabel::BreachTitle,
                    Text::new("BREACH MODE // SCANNING"),
                    TextFont::from_font_size(FontSize::Px(15.0)),
                    TextColor(Palette::CYAN),
                ));
                card.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(5.0),
                        margin: UiRect::vertical(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(Palette::BG_VOID),
                ))
                .with_children(|track| {
                    track.spawn((
                        HudBar::BreachTime,
                        Node {
                            width: Val::Percent(100.0),
                            height: Val::Percent(100.0),
                            ..default()
                        },
                        BackgroundColor(Palette::CYAN),
                    ));
                });
                card.spawn((
                    HudLabel::BreachOptions,
                    Text::new("[TAB] Cycle  [1-3 / LMB] Execute  [Q/ESC] Exit"),
                    TextFont::from_font_size(FontSize::Px(13.0)),
                    TextColor(Palette::TEXT_PRIMARY),
                ));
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

#[derive(SystemParam)]
struct HudStateRead<'w, 's> {
    real_time: Res<'w, Time<Real>>,
    player_q: Query<
        'w,
        's,
        (
            &'static Transform,
            &'static Health,
            &'static DashState,
            Option<&'static WeaponLoadout>,
        ),
        With<Player>,
    >,
    energy: Res<'w, EnergyPool>,
    trace: Res<'w, TraceMeter>,
    breach: Res<'w, BreachState>,
    chains: Res<'w, ChainTracker>,
    session: Res<'w, RunSession>,
    boss_state: Res<'w, ArchitectEncounterState>,
    facility: Res<'w, GeneratedFacility>,
    trauma: Res<'w, CameraTrauma>,
    save: ResMut<'w, SaveData>,
    chain_events: MessageReader<'w, 's, ChainReactionEvent>,
    banner: ResMut<'w, HudBannerState>,
    shops: Query<'w, 's, (&'static Transform, &'static ShopTerminal)>,
    repairs: Query<'w, 's, (&'static Transform, &'static RepairStation)>,
    gates: Query<'w, 's, &'static Transform, With<SectorGateNode>>,
    extracts: Query<'w, 's, &'static Transform, With<ExtractionNode>>,
}

#[derive(SystemParam)]
struct HudWidgetQueries<'w, 's> {
    bars: Query<'w, 's, (&'static HudBar, &'static mut Node)>,
    labels: Query<'w, 's, (&'static HudLabel, &'static mut Text)>,
    minimap: Query<
        'w,
        's,
        (
            &'static MinimapCell,
            &'static mut BackgroundColor,
            &'static mut BorderColor,
        ),
    >,
    dmg_border:
        Query<'w, 's, &'static mut BorderColor, (With<DamageVignette>, Without<MinimapCell>)>,
    breach_root: Query<'w, 's, &'static mut Visibility, With<BreachOverlayRoot>>,
}

fn sync_hud_ui(mut state: HudStateRead, mut widgets: HudWidgetQueries) {
    let real_dt = state.real_time.delta_secs();
    for ev in state.chain_events.read() {
        state.banner.chain_text = format!("CHAIN x{} // {}", ev.chain_count, ev.kind.label());
        state.banner.chain_timer = 2.2;
    }
    if state.banner.chain_timer > 0.0 {
        state.banner.chain_timer = (state.banner.chain_timer - real_dt).max(0.0);
        if state.banner.chain_timer <= 0.0 {
            state.banner.chain_text.clear();
        }
    }

    if state.breach.active && !state.save.tutorial_flags.breach_hint_seen {
        state.save.tutorial_flags.breach_hint_seen = true;
    }

    let mut hp_pct = 0.0f32;
    let mut hp_str = String::new();
    let mut dash_str = String::new();
    let mut weapon_str = String::new();
    let mut charge_pct = 0.0f32;
    let mut compass_suffix = String::new();
    let mut interact_tip = String::new();

    if let Ok((p_tf, hp, dash, loadout)) = state.player_q.single() {
        let p_pos = p_tf.translation.truncate();
        if let Some(target_pos) = state.session.objective_world_pos {
            let d = target_pos - p_pos;
            if d.length() > 36.0 {
                let dir_label = if d.y.abs() > d.x.abs() * 1.4 {
                    if d.y > 0.0 { "N" } else { "S" }
                } else if d.x.abs() > d.y.abs() * 1.4 {
                    if d.x > 0.0 { "E" } else { "W" }
                } else if d.y > 0.0 && d.x > 0.0 {
                    "NE"
                } else if d.y > 0.0 {
                    "NW"
                } else if d.x > 0.0 {
                    "SE"
                } else {
                    "SW"
                };
                compass_suffix = format!(" [{dir_label} {:.0}px]", d.length());
            }
        }
        for (stf, shop) in &state.shops {
            if shop.uses_left > 0 && p_pos.distance(stf.translation.truncate()) <= 64.0 {
                interact_tip = "[E] TERMINAL: BUY MODULE (20 FRAG) / MEDKIT (12 FRAG)".to_owned();
            }
        }
        for (rtf, st) in &state.repairs {
            if !st.used && p_pos.distance(rtf.translation.truncate()) <= 64.0 {
                interact_tip = "[E] MEDBAY: RESTORE +40 INTEGRITY & +50 ENERGY".to_owned();
            }
        }
        for gtf in &state.gates {
            if p_pos.distance(gtf.translation.truncate()) <= 72.0 {
                interact_tip = if state.session.has_breach_key {
                    "[E] UNLOCK SECTOR GATE".to_owned()
                } else {
                    "GATE SEALED - BREACH KEY NEEDED (ELITE / RELAY PUZZLE)".to_owned()
                };
            }
        }
        for etf in &state.extracts {
            if p_pos.distance(etf.translation.truncate()) <= 68.0 {
                interact_tip = "[E] UPLINK EXTRACTION (BANK 100% FRAGMENTS)".to_owned();
            }
        }
        hp_pct = (hp.current / hp.max.max(1.0) * 100.0).clamp(0.0, 100.0);
        hp_str = format!("INTEGRITY {:.0} / {:.0}", hp.current.ceil(), hp.max);
        let breach_cd = if state.breach.lockout_remaining > 0.0 {
            format!("LOCKED {:.1}s", state.breach.lockout_remaining)
        } else if state.breach.cooldown_remaining > 0.05 {
            format!("BREACH CD {:.1}s", state.breach.cooldown_remaining)
        } else {
            "BREACH READY [Q/RMB]".to_owned()
        };
        let dash_cd = if dash.cooldown_remaining <= 0.01 {
            "DASH READY [SPACE]".to_owned()
        } else {
            format!("DASH CD {:.1}s", dash.cooldown_remaining)
        };
        dash_str = format!("{breach_cd}  |  {dash_cd}");
        if let Some(loadout) = loadout {
            let active = loadout.active_weapon();
            let detail = match active {
                crate::data::weapons::WeaponId::PulsePistol => {
                    if loadout.charge_ratio() >= 0.99 {
                        " [CHARGED]".to_owned()
                    } else {
                        String::new()
                    }
                }
                crate::data::weapons::WeaponId::ScatterShotgun => {
                    if loadout.reload_timer > 0.0 {
                        format!(
                            " [{}/{} RELOAD]",
                            loadout.shotgun_shells,
                            tuning::SHOTGUN_MAG_SIZE
                        )
                    } else {
                        format!(" [{}/{}]", loadout.shotgun_shells, tuning::SHOTGUN_MAG_SIZE)
                    }
                }
                crate::data::weapons::WeaponId::RapidSmg => {
                    if loadout.smg_overheat_timer > 0.0 {
                        " [OVERHEAT - R VENT]".to_owned()
                    } else if loadout.smg_vent_buff_timer > 0.0 {
                        " [OVERCLOCKED]".to_owned()
                    } else {
                        format!(" [HEAT {:.0}%]", loadout.smg_heat * 100.0)
                    }
                }
                crate::data::weapons::WeaponId::EnergyLance => {
                    if loadout.fire_cooldown > 0.05 {
                        format!(" [CD {:.1}s]", loadout.fire_cooldown)
                    } else {
                        " [12E BEAM]".to_owned()
                    }
                }
            };
            weapon_str = format!(
                "[{}/{}] {}{detail}",
                loadout.active_idx + 1,
                loadout.unlocked.len(),
                WeaponSpec::get(active).name
            );
            charge_pct = loadout.charge_ratio() * 100.0;
        }
    }

    let en_pct = (state.energy.current / state.energy.max.max(1.0) * 100.0).clamp(0.0, 100.0);
    let breach_pct = state.breach.remaining_fraction() * 100.0;
    for (bar, mut node) in &mut widgets.bars {
        match bar {
            HudBar::Hp => node.width = Val::Percent(hp_pct),
            HudBar::Energy => node.width = Val::Percent(en_pct),
            HudBar::Charge => node.width = Val::Percent(charge_pct),
            HudBar::BreachTime => node.width = Val::Percent(breach_pct),
        }
    }

    let firewall_tag = if state.trace.current >= tuning::TRACE_THRESHOLD_FIREWALL {
        " [FIREWALL +50%]"
    } else if state.trace.current >= tuning::TRACE_THRESHOLD_DRONE {
        " [DRONE ALERT]"
    } else {
        ""
    };

    let (breach_title_str, breach_opts_str) = if state.breach.active {
        let title_str = if let Some(cand) = state.breach.selected() {
            let status = if let Some(reason) = cand.fail_reason {
                reason.message()
            } else {
                "LOCKED ON - READY"
            };
            format!(
                "BREACH [{}/{}] {:?} // COST {:.0} // {}",
                state.breach.selected_idx + 1,
                state.breach.candidates.len(),
                cand.kind,
                cand.effective_cost,
                status
            )
        } else {
            "BREACH MODE // NO TARGETS IN RANGE".to_owned()
        };
        let opts_str = if let Some(cand) = state.breach.selected() {
            let mut lines = Vec::new();
            for (i, v) in cand.variants.iter().enumerate() {
                let cost = crate::hacking::effects::compute_effective_cost(
                    crate::hacking::effects::cost_and_trace_for_variant(*v).0,
                    state.trace.current,
                );
                lines.push(format!(
                    "[{}] {} ({:.0}E): {}",
                    i + 1,
                    v.label(),
                    cost,
                    v.preview()
                ));
            }
            lines.push("[TAB] Cycle Target  |  [LMB/ENTER] Execute  |  [Q/ESC] Exit".to_owned());
            lines.join("\n")
        } else {
            "Move closer or hack a Camera for LOS-free relay.\n[Q/ESC] Exit".to_owned()
        };
        (title_str, opts_str)
    } else {
        (String::new(), String::new())
    };

    for (label, mut text) in &mut widgets.labels {
        match label {
            HudLabel::Hp if !hp_str.is_empty() => text.0 = hp_str.clone(),
            HudLabel::Energy => {
                text.0 = format!(
                    "ENERGY {:.0}/{:.0} | TRACE {:.0}%{firewall_tag}",
                    state.energy.current, state.energy.max, state.trace.current
                );
            }
            HudLabel::Weapon if !weapon_str.is_empty() => text.0 = weapon_str.clone(),
            HudLabel::Dash if !dash_str.is_empty() => text.0 = dash_str.clone(),
            HudLabel::Objective => {
                if state.boss_state.spawned && !state.boss_state.defeated {
                    text.0 = format!(
                        "{} // ARCHITECT HP {:.0}/{:.0} (SHIELD {:.0})",
                        state.boss_state.phase.label(),
                        state.boss_state.hp.ceil(),
                        state.boss_state.max_hp,
                        state.boss_state.shield.ceil(),
                    );
                } else if let Some(ext) = state.session.extraction_timer {
                    text.0 = format!(
                        "COLLAPSE IN {:.1}s - {}{compass_suffix}",
                        ext, state.session.objective_text
                    );
                } else {
                    text.0 = format!("{}{compass_suffix}", state.session.objective_text);
                }
            }
            HudLabel::Seed => {
                let key_str = if state.session.has_breach_key {
                    "KEY:YES"
                } else {
                    "KEY:NO"
                };
                text.0 = format!(
                    "SEC {} // {} // FRAG {} // {key_str}",
                    state.session.sector, state.session.seed_label, state.session.fragments_earned,
                );
            }
            HudLabel::Chain => {
                if state.chains.count > 0 && !state.banner.chain_text.is_empty() {
                    text.0 = state.banner.chain_text.clone();
                } else {
                    text.0.clear();
                }
            }
            HudLabel::BreachStatus => {
                if !interact_tip.is_empty() {
                    text.0 = interact_tip.clone();
                } else {
                    text.0 = state
                        .breach
                        .status_banner
                        .as_ref()
                        .map(|(msg, _)| msg.clone())
                        .unwrap_or_default();
                }
            }
            HudLabel::Tutorial => {
                if !state.save.tutorial_flags.breach_hint_seen && state.session.sector == 1 {
                    text.0 = "TIP: Press [Q] or hold [RMB] for BREACH MODE. Hack CAMERAS for LOS-free relays.".to_owned();
                } else {
                    text.0.clear();
                }
            }
            HudLabel::BreachTitle if state.breach.active => text.0 = breach_title_str.clone(),
            HudLabel::BreachOptions if state.breach.active => text.0 = breach_opts_str.clone(),
            _ => {}
        }
    }

    if let Some(sec) = state.facility.current_sector() {
        for (cell, mut bg, mut border) in &mut widgets.minimap {
            if let Some(r) = sec.rooms.get(cell.0) {
                let is_cur = cell.0 == state.facility.current_room_id;
                bg.0 = if is_cur {
                    Palette::CYAN
                } else if r.visited && r.cleared {
                    Palette::SUCCESS
                } else if r.visited {
                    Palette::VIOLET
                } else if r.room_type == RoomType::Elite {
                    Palette::ORANGE
                } else if r.room_type == RoomType::SectorGate {
                    Palette::MAGENTA
                } else {
                    Color::srgba(0.18, 0.22, 0.30, 0.7)
                };
                *border = BorderColor::all(if is_cur {
                    Color::WHITE
                } else {
                    Palette::WALL_EDGE
                });
            } else {
                bg.0 = Color::NONE;
                *border = BorderColor::all(Color::NONE);
            }
        }
    }

    if let Ok(mut vis) = widgets.breach_root.single_mut() {
        *vis = if state.breach.active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }

    if let Ok(mut border) = widgets.dmg_border.single_mut() {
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

            root.commands().entity(resume_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Playing);
                },
            );
            root.commands().entity(restart_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Loading);
                },
            );
            root.commands().entity(menu_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                },
            );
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
                    "SEED: {}  |  KILLS: {}  |  HACKS: {}  |  TIME: {:.1}s  |  FRAGMENTS: +{}",
                    session.seed_label,
                    session.kills,
                    session.hacks_performed,
                    session.elapsed_secs,
                    session.fragments_earned
                )),
                TextFont::from_font_size(FontSize::Px(15.0)),
                TextColor(Palette::TEXT_PRIMARY),
                Node {
                    margin: UiRect::bottom(Val::Px(24.0)),
                    ..default()
                },
            ));

            let retry_btn =
                spawn_styled_button(root, "ONE MORE RUN [R / ENTER]", Palette::CYAN, 290.0);
            let menu_btn =
                spawn_styled_button(root, "MAIN TERMINAL [ESC]", Palette::MAGENTA, 290.0);

            root.commands().entity(retry_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Playing);
                },
            );
            root.commands().entity(menu_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                },
            );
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

fn setup_upgrade_select_ui(
    mut commands: Commands,
    offer: Res<UpgradeOfferState>,
    applied: Res<AppliedUpgrades>,
    session: Res<RunSession>,
) {
    commands
        .spawn((
            UpgradeOverlayRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::srgba(0.018, 0.024, 0.042, 0.90)),
            DespawnOnExit(GameState::UpgradeSelect),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("SELECT BREACH MODULE"),
                TextFont::from_font_size(FontSize::Px(32.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(6.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(format!(
                    "FRAGMENTS: {}  |  PRESS [1-3] OR CLICK CARD  |  [R] REROLL ({} FRAG)",
                    session.fragments_earned, offer.reroll_cost
                )),
                TextFont::from_font_size(FontSize::Px(14.0)),
                TextColor(Palette::TEXT_MUTED),
                Node {
                    margin: UiRect::bottom(Val::Px(22.0)),
                    ..default()
                },
            ));

            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(18.0),
                margin: UiRect::bottom(Val::Px(20.0)),
                ..default()
            })
            .with_children(|row| {
                for (idx, &id) in offer.choices.iter().enumerate() {
                    let def = UpgradeDef::get(id);
                    let accent = match def.rarity {
                        Rarity::Common => Palette::CYAN,
                        Rarity::Uncommon => Palette::VIOLET,
                        Rarity::Rare => Palette::ORANGE,
                        Rarity::Cursed => Palette::MAGENTA,
                    };
                    let cur_stack = applied.stacks(id);
                    let card_label = format!(
                        "[{}] {} ({})\n{} | STACK {} -> {}\n{}",
                        idx + 1,
                        def.name,
                        def.rarity.label(),
                        def.category.label(),
                        cur_stack,
                        cur_stack + 1,
                        def.description
                    );
                    let mut btn = row.spawn((
                        UiButton,
                        Hovered::default(),
                        ButtonStyle {
                            normal_bg: Palette::BG_PANEL,
                            hover_bg: Color::srgb(0.09, 0.12, 0.20),
                            normal_border: accent,
                            hover_border: Color::WHITE,
                        },
                        Node {
                            width: Val::Px(300.0),
                            height: Val::Px(170.0),
                            padding: UiRect::all(Val::Px(14.0)),
                            border: UiRect::all(Val::Px(2.0)),
                            border_radius: BorderRadius::all(Val::Px(6.0)),
                            justify_content: JustifyContent::Center,
                            align_items: AlignItems::FlexStart,
                            ..default()
                        },
                        BackgroundColor(Palette::BG_PANEL),
                        BorderColor::all(accent),
                    ));
                    btn.with_children(|inner| {
                        inner.spawn((
                            Text::new(card_label),
                            TextFont::from_font_size(FontSize::Px(14.0)),
                            TextColor(Palette::TEXT_PRIMARY),
                        ));
                    });
                    let card_ent = btn.id();
                    row.commands().entity(card_ent).observe(
                        move |_: On<Activate>, mut w: MessageWriter<UpgradeChosenEvent>| {
                            w.write(UpgradeChosenEvent { id });
                        },
                    );
                }
            });

            let reroll_btn = spawn_styled_button(
                root,
                &format!("REROLL OFFER [R] ({} FRAG)", offer.reroll_cost),
                Palette::ORANGE,
                280.0,
            );
            root.commands().entity(reroll_btn).observe(
                |_: On<Activate>, mut w: MessageWriter<RerollUpgradeRequest>| {
                    w.write(RerollUpgradeRequest);
                },
            );
        });
}

fn handle_upgrade_select_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    offer: Res<UpgradeOfferState>,
    mut chosen: MessageWriter<UpgradeChosenEvent>,
    mut reroll: MessageWriter<RerollUpgradeRequest>,
) {
    let Some(keys) = keys else {
        return;
    };
    if keys.just_pressed(KeyCode::Digit1)
        && let Some(&id) = offer.choices.first()
    {
        chosen.write(UpgradeChosenEvent { id });
    } else if keys.just_pressed(KeyCode::Digit2)
        && let Some(&id) = offer.choices.get(1)
    {
        chosen.write(UpgradeChosenEvent { id });
    } else if keys.just_pressed(KeyCode::Digit3)
        && let Some(&id) = offer.choices.get(2)
    {
        chosen.write(UpgradeChosenEvent { id });
    } else if keys.just_pressed(KeyCode::KeyR) {
        reroll.write(RerollUpgradeRequest);
    }
}

#[derive(Component)]
struct CacheStatusText;

#[derive(Component)]
struct SettingsText;

fn setup_cache_shop_ui(mut commands: Commands, save: Res<SaveData>, cfg: Res<RunConfig>) {
    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(20.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.018, 0.024, 0.042, 0.94)),
            DespawnOnExit(GameState::MetaShop),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("THE CACHE // PERMANENT UPLINKS"),
                TextFont::from_font_size(FontSize::Px(32.0)),
                TextColor(Palette::ORANGE),
                Node {
                    margin: UiRect::bottom(Val::Px(6.0)),
                    ..default()
                },
            ));
            root.spawn((
                CacheStatusText,
                Text::new(format!(
                    "BANKED FRAGMENTS: {}  |  WINS: {}  |  ESCALATION: +{}",
                    save.fragments, save.best_progress.wins, cfg.escalation_level
                )),
                TextFont::from_font_size(FontSize::Px(15.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(14.0)),
                    ..default()
                },
            ));

            root.spawn(Node {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::Center,
                column_gap: Val::Px(10.0),
                row_gap: Val::Px(8.0),
                width: Val::Px(960.0),
                margin: UiRect::bottom(Val::Px(14.0)),
                ..default()
            })
            .with_children(|grid| {
                for &item in &MetaItemId::ALL {
                    let label = match meta_item_cost(&save, item) {
                        Some(cost) => format!("{} [{}F]", item.name(), cost),
                        None => format!("{} [MAXED]", item.name()),
                    };
                    let btn = spawn_styled_button(grid, &label, Palette::ORANGE, 300.0);
                    grid.commands().entity(btn).observe(
                        move |_: On<Activate>, mut w: MessageWriter<MetaPurchaseRequest>| {
                            w.write(MetaPurchaseRequest { item });
                        },
                    );
                }
            });

            let esc_btn =
                spawn_styled_button(root, "CYCLE ESCALATION TIER", Palette::VIOLET, 260.0);
            let back_btn = spawn_styled_button(root, "RETURN [ESC]", Palette::CYAN, 260.0);

            root.commands().entity(esc_btn).observe(
                |_: On<Activate>, mut cfg: ResMut<RunConfig>, save: Res<SaveData>| {
                    if save.unlocks.escalation_unlocked {
                        cfg.escalation_level = (cfg.escalation_level + 1) % 4;
                    }
                },
            );
            root.commands().entity(back_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                },
            );
        });
}

fn sync_cache_shop_text(
    save: Res<SaveData>,
    cfg: Res<RunConfig>,
    mut q: Query<&mut Text, With<CacheStatusText>>,
) {
    if let Ok(mut t) = q.single_mut() {
        t.0 = format!(
            "BANKED FRAGMENTS: {}  |  WINS: {}  |  ESCALATION: +{}",
            save.fragments, save.best_progress.wins, cfg.escalation_level
        );
    }
}

fn setup_settings_ui(mut commands: Commands, save: Res<SaveData>, status: Res<SaveStatus>) {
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
            BackgroundColor(Color::srgba(0.018, 0.024, 0.042, 0.94)),
            DespawnOnExit(GameState::Settings),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new("SYSTEM SETTINGS"),
                TextFont::from_font_size(FontSize::Px(32.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(10.0)),
                    ..default()
                },
            ));
            let notice = status
                .notice
                .as_deref()
                .unwrap_or("ATOMIC PROFILE SYNCED");
            root.spawn((
                SettingsText,
                Text::new(format!(
                    "MASTER {:.0}% | MUSIC {:.0}% | SFX {:.0}% | SHAKE: {} | SAFE MODE: {} | AIM ASSIST: {} | DASH: {:?} | {}",
                    save.settings.master_volume * 100.0,
                    save.settings.music_volume * 100.0,
                    save.settings.sfx_volume * 100.0,
                    save.settings.screen_shake,
                    save.settings.photosensitivity_safe,
                    save.settings.aim_assist,
                    save.settings.key_bindings.dash,
                    notice
                )),
                TextFont::from_font_size(FontSize::Px(13.5)),
                TextColor(Palette::TEXT_PRIMARY),
                Node {
                    margin: UiRect::bottom(Val::Px(16.0)),
                    ..default()
                },
            ));

            let b_master = spawn_styled_button(root, "CYCLE MASTER VOLUME", Palette::CYAN, 280.0);
            let b_music = spawn_styled_button(root, "CYCLE MUSIC VOLUME", Palette::VIOLET, 280.0);
            let b_sfx = spawn_styled_button(root, "CYCLE SFX VOLUME", Palette::VIOLET, 280.0);
            let b_safe = spawn_styled_button(root, "TOGGLE PHOTOSENSITIVITY-SAFE", Palette::ORANGE, 280.0);
            let b_shake = spawn_styled_button(root, "TOGGLE SCREEN SHAKE / MOTION", Palette::ORANGE, 280.0);
            let b_rebind = spawn_styled_button(root, "CYCLE DASH KEY [SPACE/SHIFT]", Palette::CYAN, 280.0);
            let b_back = spawn_styled_button(root, "SAVE & RETURN [ESC]", Palette::MAGENTA, 280.0);

            root.commands().entity(b_master).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.master_volume = if save.settings.master_volume > 0.85 {
                        0.25
                    } else {
                        (save.settings.master_volume + 0.25).min(1.0)
                    };
                },
            );
            root.commands().entity(b_music).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.music_volume = if save.settings.music_volume > 0.85 {
                        0.0
                    } else {
                        (save.settings.music_volume + 0.25).min(1.0)
                    };
                },
            );
            root.commands().entity(b_sfx).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.sfx_volume = if save.settings.sfx_volume > 0.85 {
                        0.25
                    } else {
                        (save.settings.sfx_volume + 0.25).min(1.0)
                    };
                },
            );
            root.commands().entity(b_safe).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.photosensitivity_safe = !save.settings.photosensitivity_safe;
                    save.settings.reduce_motion = save.settings.photosensitivity_safe;
                },
            );
            root.commands().entity(b_shake).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.screen_shake = !save.settings.screen_shake;
                },
            );
            root.commands().entity(b_rebind).observe(
                |_: On<Activate>, mut save: ResMut<SaveData>| {
                    save.settings.key_bindings.dash = match save.settings.key_bindings.dash {
                        RebindKey::Space => RebindKey::ShiftLeft,
                        _ => RebindKey::Space,
                    };
                },
            );
            root.commands().entity(b_back).observe(
                |_: On<Activate>,
                 save: Res<SaveData>,
                 status: Res<SaveStatus>,
                 mut next: ResMut<NextState<GameState>>| {
                    if let Some(ref path) = status.path {
                        let _ = save_atomic(path, &save);
                    }
                    next.set_if_different(GameState::Menu);
                },
            );
        });
}

fn sync_settings_text(save: Res<SaveData>, mut q: Query<&mut Text, With<SettingsText>>) {
    if let Ok(mut t) = q.single_mut() {
        t.0 = format!(
            "MASTER {:.0}% | MUSIC {:.0}% | SFX {:.0}% | SHAKE: {} | SAFE MODE: {} | AIM ASSIST: {} | DASH: {:?}",
            save.settings.master_volume * 100.0,
            save.settings.music_volume * 100.0,
            save.settings.sfx_volume * 100.0,
            save.settings.screen_shake,
            save.settings.photosensitivity_safe,
            save.settings.aim_assist,
            save.settings.key_bindings.dash,
        );
    }
}

fn setup_victory_ui(mut commands: Commands, session: Res<RunSession>, save: Res<SaveData>) {
    let is_full_win = matches!(session.outcome, Some(RunOutcome::Victory));
    let headline = if is_full_win {
        "ARCHITECT SEVERED // EXTRACTION COMPLETE"
    } else {
        "EARLY UPLINK EXTRACTED // FRAGMENTS BANKED"
    };
    let epilogue = if is_full_win {
        "TRANSMISSION: Core firewall dissolved. The Architect sleeps across encrypted shards. NEON//BREACH built in Rust + Bevy."
    } else {
        "TRANSMISSION: Tactical withdrawal confirmed. 100% of salvaged Data Fragments secured in The Cache."
    };

    commands
        .spawn((
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                padding: UiRect::all(Val::Px(24.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.015, 0.035, 0.055, 0.92)),
            DespawnOnExit(GameState::Victory),
        ))
        .with_children(|root| {
            root.spawn((
                Text::new(headline),
                TextFont::from_font_size(FontSize::Px(34.0)),
                TextColor(Palette::CYAN),
                Node {
                    margin: UiRect::bottom(Val::Px(12.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(format!(
                    "SEED: {}  |  SECTOR: {}  |  TIME: {:.1}s  |  KILLS: {}  |  HACKS: {}  |  +{} FRAG (BANK: {})",
                    session.seed_label,
                    session.sector,
                    session.elapsed_secs,
                    session.kills,
                    session.hacks_performed,
                    session.fragments_earned,
                    save.fragments
                )),
                TextFont::from_font_size(FontSize::Px(15.0)),
                TextColor(Palette::TEXT_PRIMARY),
                Node {
                    margin: UiRect::bottom(Val::Px(12.0)),
                    ..default()
                },
            ));
            root.spawn((
                Text::new(epilogue),
                TextFont::from_font_size(FontSize::Px(13.5)),
                TextColor(Palette::TEXT_MUTED),
                Node {
                    margin: UiRect::bottom(Val::Px(22.0)),
                    ..default()
                },
            ));

            let replay_btn =
                spawn_styled_button(root, "ONE MORE RUN [R / ENTER]", Palette::CYAN, 290.0);
            let cache_btn = spawn_styled_button(root, "THE CACHE [C]", Palette::ORANGE, 290.0);
            let menu_btn =
                spawn_styled_button(root, "MAIN TERMINAL [ESC]", Palette::MAGENTA, 290.0);

            root.commands().entity(replay_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Playing);
                },
            );
            root.commands().entity(cache_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::MetaShop);
                },
            );
            root.commands().entity(menu_btn).observe(
                |_: On<Activate>, mut next: ResMut<NextState<GameState>>| {
                    next.set_if_different(GameState::Menu);
                },
            );
        });
}

/// UI plugin handling menus, HUD, Breach overlay, Upgrades, MetaShop, Settings, pause, and end screens.
pub struct GameUiPlugin;

impl Plugin for GameUiPlugin {
    fn build(&self, app: &mut App) {
        let _ = tuning::PLAYER_MAX_HP;
        app.init_resource::<HudBannerState>()
            .add_systems(OnEnter(GameState::Menu), setup_menu_ui)
            .add_systems(OnEnter(GameState::MetaShop), setup_cache_shop_ui)
            .add_systems(OnEnter(GameState::Settings), setup_settings_ui)
            .add_systems(OnEnter(ActiveRun), setup_hud_ui)
            .add_systems(OnEnter(GameState::Paused), setup_pause_ui)
            .add_systems(OnEnter(GameState::UpgradeSelect), setup_upgrade_select_ui)
            .add_systems(OnEnter(GameState::GameOver), setup_gameover_ui)
            .add_systems(OnEnter(GameState::Victory), setup_victory_ui)
            .add_systems(
                Update,
                (
                    handle_menu_keys.run_if(in_state(GameState::Menu)),
                    sync_cache_shop_text.run_if(in_state(GameState::MetaShop)),
                    sync_settings_text.run_if(in_state(GameState::Settings)),
                    handle_upgrade_select_keys.run_if(in_state(GameState::UpgradeSelect)),
                    sync_hud_ui.run_if(in_state(GameState::Playing)),
                    update_button_hover_styles,
                )
                    .in_set(PresentationSet::UiSync),
            );
    }
}

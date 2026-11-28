use std::sync::Arc;

use bevy::audio::{
    AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, PlaybackSettings, Volume,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use rand::RngExt;

use crate::app::{CosmeticRng, PresentationSet};
use crate::boss::ArchitectEncounterState;
use crate::combat::{DeathEvent, Faction, HitEvent};
use crate::data::weapons::WeaponId;
use crate::enemies::{AiState, Enemy};
use crate::game_state::GameState;
use crate::hacking::{
    BreachState, ChainReactionEvent, HackFailedEvent, HackSucceededEvent, HackVariant,
    OverloadDetonatedEvent,
};
use crate::player::{DashState, Player};
use crate::save::SaveData;
use crate::weapons::WeaponFiredEvent;

const SAMPLE_RATE: u32 = 44_100;

/// Procedural waveform variants synthesized at startup into WAV buffers (§11.3).
#[derive(Debug, Clone, Copy)]
pub enum WaveShape {
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
}

/// Parameters for synthesizing a mono 16-bit PCM WAV clip.
#[derive(Debug, Clone, Copy)]
pub struct SynthSpec {
    pub shape: WaveShape,
    pub freq_start: f32,
    pub freq_end: f32,
    pub duration_secs: f32,
    pub attack_secs: f32,
    pub decay_secs: f32,
    pub gain: f32,
    pub seed: u64,
}

/// Synthesizes a mono 16-bit PCM WAV byte buffer from oscillator + pitch sweep + ADSR parameters.
pub fn synthesize_wav(spec: SynthSpec) -> Vec<u8> {
    let total_samples = ((SAMPLE_RATE as f32) * spec.duration_secs).max(1.0) as u32;
    let data_bytes = total_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let mut phase = 0.0f32;
    let mut noise_state = spec.seed ^ 0x9E37_79B9_7F4A_7C15;
    let mut lp_prev = 0.0f32;

    for i in 0..total_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let progress = (t / spec.duration_secs).clamp(0.0, 1.0);
        let freq = spec.freq_start + (spec.freq_end - spec.freq_start) * progress;
        phase = (phase + freq / SAMPLE_RATE as f32).fract();

        let raw = match spec.shape {
            WaveShape::Sine => (phase * std::f32::consts::TAU).sin(),
            WaveShape::Square => {
                if phase < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            WaveShape::Saw => phase * 2.0 - 1.0,
            WaveShape::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            WaveShape::Noise => {
                noise_state ^= noise_state << 13;
                noise_state ^= noise_state >> 7;
                noise_state ^= noise_state << 17;
                let norm = (noise_state & 0xFFFF) as f32 / 32768.0 - 1.0;
                lp_prev = lp_prev * 0.6 + norm * 0.4;
                lp_prev
            }
        };

        let attack_env = if spec.attack_secs > 1e-4 {
            (t / spec.attack_secs).min(1.0)
        } else {
            1.0
        };
        let release_t = (spec.duration_secs - t).max(0.0);
        let release_env = if spec.decay_secs > 1e-4 {
            (release_t / spec.decay_secs).min(1.0)
        } else {
            1.0
        };
        let env = attack_env * release_env;
        let sample = (raw * env * spec.gain).clamp(-1.0, 1.0);
        let pcm = (sample * i16::MAX as f32) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }

    wav
}

/// Resource holding handles to all pre-synthesized in-memory WAV sound effects.
#[derive(Resource, Debug, Clone)]
pub struct AudioBank {
    pub pistol: Handle<AudioSource>,
    pub pistol_charged: Handle<AudioSource>,
    pub shotgun: Handle<AudioSource>,
    pub smg: Handle<AudioSource>,
    pub lance: Handle<AudioSource>,
    pub dash: Handle<AudioSource>,
    pub hit: Handle<AudioSource>,
    pub crit: Handle<AudioSource>,
    pub hurt: Handle<AudioSource>,
    pub enemy_kill: Handle<AudioSource>,
    pub ui_click: Handle<AudioSource>,
    pub hack_enter: Handle<AudioSource>,
    pub hack_success: Handle<AudioSource>,
    pub hack_fail: Handle<AudioSource>,
    pub overload_boom: Handle<AudioSource>,
    pub chain_ping: Handle<AudioSource>,
    pub door_lock: Handle<AudioSource>,
    pub music_calm: Handle<AudioSource>,
    pub music_combat: Handle<AudioSource>,
    pub music_boss: Handle<AudioSource>,
}

/// Synthesizes a 6-second looping cyberpunk pentatonic synth stem at `bpm` (§11.3).
fn synthesize_music_stem(notes_hz: &[f32], step_secs: f32, shape: WaveShape, gain: f32) -> Vec<u8> {
    let total_secs = step_secs * notes_hz.len() as f32;
    let total_samples = ((SAMPLE_RATE as f32) * total_secs) as u32;
    let data_bytes = total_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());

    let mut phase = 0.0f32;
    for i in 0..total_samples {
        let t = i as f32 / SAMPLE_RATE as f32;
        let step_idx = ((t / step_secs) as usize) % notes_hz.len();
        let step_t = (t % step_secs) / step_secs;
        let freq = notes_hz[step_idx];
        phase = (phase + freq / SAMPLE_RATE as f32).fract();
        let wave = match shape {
            WaveShape::Sine => (phase * std::f32::consts::TAU).sin(),
            WaveShape::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
            WaveShape::Saw => (phase * 2.0 - 1.0) * 0.65,
            WaveShape::Square => {
                if phase < 0.5 {
                    0.6
                } else {
                    -0.6
                }
            }
            WaveShape::Noise => 0.0,
        };
        let env = (1.0 - step_t).powf(0.8) * (step_t * 14.0).min(1.0);
        let sample = (wave * env * gain).clamp(-1.0, 1.0);
        let pcm = (sample * i16::MAX as f32) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

/// Identifies each adaptive procedural music layer.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MusicLayer {
    Calm,
    Combat,
    Boss,
}

fn add_wav(sources: &mut Assets<AudioSource>, bytes: Vec<u8>) -> Handle<AudioSource> {
    sources.add(AudioSource {
        bytes: Arc::from(bytes),
    })
}

fn init_audio_bank(mut commands: Commands, mut sources: ResMut<Assets<AudioSource>>) {
    let s = |shape, freq_start, freq_end, duration_secs, attack_secs, decay_secs, gain, seed| {
        synthesize_wav(SynthSpec {
            shape,
            freq_start,
            freq_end,
            duration_secs,
            attack_secs,
            decay_secs,
            gain,
            seed,
        })
    };
    let bank = AudioBank {
        pistol: add_wav(
            &mut sources,
            s(
                WaveShape::Triangle,
                760.0,
                220.0,
                0.09,
                0.004,
                0.07,
                0.35,
                1,
            ),
        ),
        pistol_charged: add_wav(
            &mut sources,
            s(WaveShape::Saw, 980.0, 160.0, 0.16, 0.004, 0.13, 0.42, 2),
        ),
        shotgun: add_wav(
            &mut sources,
            s(WaveShape::Noise, 320.0, 60.0, 0.19, 0.003, 0.16, 0.55, 15),
        ),
        smg: add_wav(
            &mut sources,
            s(
                WaveShape::Square,
                860.0,
                340.0,
                0.045,
                0.002,
                0.035,
                0.24,
                16,
            ),
        ),
        lance: add_wav(
            &mut sources,
            s(WaveShape::Saw, 1480.0, 240.0, 0.26, 0.004, 0.22, 0.50, 17),
        ),
        dash: add_wav(
            &mut sources,
            s(WaveShape::Noise, 500.0, 180.0, 0.14, 0.01, 0.12, 0.32, 3),
        ),
        hit: add_wav(
            &mut sources,
            s(WaveShape::Square, 320.0, 120.0, 0.06, 0.002, 0.05, 0.24, 4),
        ),
        crit: add_wav(
            &mut sources,
            s(WaveShape::Sine, 1040.0, 520.0, 0.12, 0.003, 0.10, 0.38, 5),
        ),
        hurt: add_wav(
            &mut sources,
            s(WaveShape::Saw, 180.0, 65.0, 0.22, 0.005, 0.18, 0.48, 6),
        ),
        enemy_kill: add_wav(
            &mut sources,
            s(WaveShape::Square, 420.0, 75.0, 0.18, 0.003, 0.15, 0.34, 7),
        ),
        ui_click: add_wav(
            &mut sources,
            s(WaveShape::Sine, 880.0, 1180.0, 0.05, 0.002, 0.04, 0.25, 8),
        ),
        hack_enter: add_wav(
            &mut sources,
            s(WaveShape::Sine, 440.0, 920.0, 0.11, 0.01, 0.08, 0.26, 9),
        ),
        hack_success: add_wav(
            &mut sources,
            s(WaveShape::Sine, 660.0, 1320.0, 0.16, 0.004, 0.12, 0.38, 10),
        ),
        hack_fail: add_wav(
            &mut sources,
            s(WaveShape::Saw, 165.0, 95.0, 0.18, 0.002, 0.14, 0.36, 11),
        ),
        overload_boom: add_wav(
            &mut sources,
            s(WaveShape::Noise, 240.0, 48.0, 0.28, 0.004, 0.24, 0.55, 12),
        ),
        chain_ping: add_wav(
            &mut sources,
            s(
                WaveShape::Triangle,
                1180.0,
                1760.0,
                0.13,
                0.003,
                0.10,
                0.32,
                13,
            ),
        ),
        door_lock: add_wav(
            &mut sources,
            s(WaveShape::Square, 240.0, 140.0, 0.10, 0.002, 0.08, 0.34, 14),
        ),
        music_calm: add_wav(
            &mut sources,
            synthesize_music_stem(
                &[110.0, 130.8, 146.8, 164.8, 196.0, 146.8, 130.8, 98.0],
                0.50,
                WaveShape::Triangle,
                0.24,
            ),
        ),
        music_combat: add_wav(
            &mut sources,
            synthesize_music_stem(
                &[110.0, 110.0, 220.0, 130.8, 164.8, 196.0, 220.0, 146.8],
                0.25,
                WaveShape::Saw,
                0.20,
            ),
        ),
        music_boss: add_wav(
            &mut sources,
            synthesize_music_stem(
                &[82.4, 164.8, 98.0, 196.0, 110.0, 220.0, 146.8, 82.4],
                0.18,
                WaveShape::Square,
                0.22,
            ),
        ),
    };
    for (layer, handle) in [
        (MusicLayer::Calm, bank.music_calm.clone()),
        (MusicLayer::Combat, bank.music_combat.clone()),
        (MusicLayer::Boss, bank.music_boss.clone()),
    ] {
        commands.spawn((
            layer,
            AudioPlayer::new(handle),
            PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
        ));
    }
    commands.insert_resource(bank);
}

/// Spawns a fire-and-forget SFX player with slight randomized pitch variation.
pub fn play_sfx(
    commands: &mut Commands,
    handle: &Handle<AudioSource>,
    save: &SaveData,
    rng: &mut CosmeticRng,
    base_gain: f32,
) {
    let vol = (save.settings.master_volume * save.settings.sfx_volume * base_gain).clamp(0.0, 1.0);
    if vol <= 0.001 {
        return;
    }
    let pitch = rng.0.random_range(0.94f32..=1.06f32);
    commands.spawn((
        AudioPlayer::new(handle.clone()),
        PlaybackSettings::DESPAWN
            .with_volume(Volume::Linear(vol))
            .with_speed(pitch),
    ));
}

#[derive(Resource, Default)]
struct PrevCombatAudioFlags {
    dashing: bool,
    breach: bool,
}

#[derive(SystemParam)]
struct CombatSfxReaders<'w, 's> {
    fired: MessageReader<'w, 's, WeaponFiredEvent>,
    hits: MessageReader<'w, 's, HitEvent>,
    deaths: MessageReader<'w, 's, DeathEvent>,
    hack_ok: MessageReader<'w, 's, HackSucceededEvent>,
    hack_fail: MessageReader<'w, 's, HackFailedEvent>,
    overloads: MessageReader<'w, 's, OverloadDetonatedEvent>,
    chains: MessageReader<'w, 's, ChainReactionEvent>,
    dash_q: Query<'w, 's, &'static DashState, With<Player>>,
    breach: Res<'w, BreachState>,
    prev: ResMut<'w, PrevCombatAudioFlags>,
}

fn play_combat_sfx(
    mut commands: Commands,
    bank: Option<Res<AudioBank>>,
    save: Res<SaveData>,
    mut rng: ResMut<CosmeticRng>,
    mut readers: CombatSfxReaders,
) {
    let Some(bank) = bank else {
        return;
    };

    for ev in readers.fired.read() {
        let handle = match (ev.weapon, ev.charged) {
            (WeaponId::PulsePistol, true) => &bank.pistol_charged,
            (WeaponId::PulsePistol, false) => &bank.pistol,
            (WeaponId::ScatterShotgun, _) => &bank.shotgun,
            (WeaponId::RapidSmg, _) => &bank.smg,
            (WeaponId::EnergyLance, _) => &bank.lance,
        };
        play_sfx(&mut commands, handle, &save, &mut rng, 0.55);
    }

    for ev in readers.hits.read() {
        if ev.target_faction == Faction::Player {
            play_sfx(&mut commands, &bank.hurt, &save, &mut rng, 0.75);
        } else if ev.is_crit {
            play_sfx(&mut commands, &bank.crit, &save, &mut rng, 0.65);
        } else {
            play_sfx(&mut commands, &bank.hit, &save, &mut rng, 0.45);
        }
    }

    for ev in readers.deaths.read() {
        if ev.faction == Faction::Enemy {
            play_sfx(&mut commands, &bank.enemy_kill, &save, &mut rng, 0.6);
        }
    }

    for ev in readers.hack_ok.read() {
        let handle = match ev.variant {
            HackVariant::DoorLock | HackVariant::DoorOpen => &bank.door_lock,
            _ => &bank.hack_success,
        };
        play_sfx(&mut commands, handle, &save, &mut rng, 0.72);
    }

    for _ in readers.hack_fail.read() {
        play_sfx(&mut commands, &bank.hack_fail, &save, &mut rng, 0.72);
    }

    for _ in readers.overloads.read() {
        play_sfx(&mut commands, &bank.overload_boom, &save, &mut rng, 0.80);
    }

    for _ in readers.chains.read() {
        play_sfx(&mut commands, &bank.chain_ping, &save, &mut rng, 0.62);
    }

    if readers.breach.active && !readers.prev.breach {
        play_sfx(&mut commands, &bank.hack_enter, &save, &mut rng, 0.55);
    }
    readers.prev.breach = readers.breach.active;

    if let Ok(dash) = readers.dash_q.single() {
        let dashing = dash.is_dashing();
        if dashing && !readers.prev.dashing {
            play_sfx(&mut commands, &bank.dash, &save, &mut rng, 0.55);
        }
        readers.prev.dashing = dashing;
    } else {
        readers.prev.dashing = false;
    }
}

fn update_adaptive_music(
    time: Res<Time<Real>>,
    save: Res<SaveData>,
    state: Res<State<GameState>>,
    boss_state: Res<ArchitectEncounterState>,
    enemies: Query<(&Enemy, &Faction)>,
    mut stems: Query<(&MusicLayer, &mut AudioSink)>,
) {
    let dt = time.delta_secs();
    let master_music =
        (save.settings.master_volume * save.settings.music_volume * 0.45).clamp(0.0, 1.0);
    let in_boss = *state.get() == GameState::Playing && boss_state.spawned && !boss_state.defeated;
    let in_combat = *state.get() == GameState::Playing
        && enemies.iter().any(|(e, f)| {
            *f == Faction::Enemy
                && matches!(e.state, AiState::Detect | AiState::Chase | AiState::Attack)
        });

    for (layer, mut sink) in &mut stems {
        let weight = match layer {
            MusicLayer::Boss => {
                if in_boss {
                    1.0
                } else {
                    0.0
                }
            }
            MusicLayer::Combat => {
                if !in_boss && in_combat {
                    0.9
                } else {
                    0.0
                }
            }
            MusicLayer::Calm => {
                if !in_boss && !in_combat {
                    0.85
                } else {
                    0.2
                }
            }
        };
        let target_vol = master_music * weight;
        let cur = sink.volume().to_linear();
        let next = cur + (target_vol - cur) * (dt * 4.0).min(1.0);
        sink.set_volume(Volume::Linear(next));
    }
}

/// Audio plugin synthesizing procedural SFX and adaptive 3-layer music stems.
pub struct GameAudioPlugin;

impl Plugin for GameAudioPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PrevCombatAudioFlags>()
            .add_systems(Startup, init_audio_bank)
            .add_systems(
                Update,
                (play_combat_sfx, update_adaptive_music).in_set(PresentationSet::CameraVfx),
            );
    }
}

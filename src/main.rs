use std::sync::Arc;

use bevy::app::AppExit;
use bevy::asset::uuid_handle;
use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::camera::Hdr;
use bevy::post_process::bloom::Bloom;
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin, MeshMaterial2d};

const SPIKE_SHADER_HANDLE: Handle<Shader> = uuid_handle!("8c3a5d10-1b2c-4f08-9e12-55a781b20001");

const SPIKE_WGSL: &str = r#"
struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) world_position: vec4<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
}

struct SpikeUniform {
    color: vec4<f32>,
    time: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
}

@group(2) @binding(0) var<uniform> material: SpikeUniform;

@fragment
fn fragment(in: VertexOutput) -> @location(0) vec4<f32> {
    let grid_uv = fract(in.uv * 8.0);
    let edge = step(0.92, grid_uv.x) + step(0.92, grid_uv.y);
    let pulse = 0.65 + 0.35 * sin(material.time * 4.0);
    let glow = clamp(edge, 0.0, 1.0) * pulse;
    return vec4<f32>(material.color.rgb * (0.15 + glow * 1.4), 1.0);
}
"#;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
struct SpikeMaterial {
    #[uniform(0)]
    color: LinearRgba,
    #[uniform(0)]
    time: f32,
    #[uniform(0)]
    _pad0: f32,
    #[uniform(0)]
    _pad1: f32,
    #[uniform(0)]
    _pad2: f32,
}

impl Material2d for SpikeMaterial {
    fn fragment_shader() -> ShaderRef {
        SPIKE_SHADER_HANDLE.into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Opaque
    }
}

fn synth_sine_wav(freq_hz: f32, secs: f32) -> Vec<u8> {
    let sample_rate = 44_100u32;
    let total_samples = (sample_rate as f32 * secs) as u32;
    let data_bytes = total_samples * 2;
    let mut wav = Vec::with_capacity(44 + data_bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&sample_rate.to_le_bytes());
    wav.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..total_samples {
        let t = i as f32 / sample_rate as f32;
        let env = (1.0 - t / secs).max(0.0);
        let sample = (t * freq_hz * std::f32::consts::TAU).sin() * 0.25 * env;
        let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        wav.extend_from_slice(&pcm.to_le_bytes());
    }
    wav
}

#[derive(Resource, Default)]
struct FrameCounter(u32);

fn setup_spike(
    mut commands: Commands,
    mut shaders: ResMut<Assets<Shader>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SpikeMaterial>>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
) {
    let _ = shaders.insert(
        &SPIKE_SHADER_HANDLE,
        Shader::from_wgsl(SPIKE_WGSL, "internal://spike.wgsl"),
    );

    commands.spawn((
        Camera2d,
        Hdr,
        Bloom::NATURAL,
        ChromaticAberration {
            intensity: 0.008,
            ..default()
        },
    ));

    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(420.0, 420.0))),
        MeshMaterial2d(materials.add(SpikeMaterial {
            color: LinearRgba::new(0.0, 0.9, 1.0, 1.0),
            time: 0.0,
            _pad0: 0.0,
            _pad1: 0.0,
            _pad2: 0.0,
        })),
    ));

    let wav_bytes = synth_sine_wav(523.25, 0.25);
    let tone = audio_sources.add(AudioSource {
        bytes: Arc::from(wav_bytes),
    });
    commands.spawn((
        AudioPlayer::new(tone),
        PlaybackSettings::DESPAWN.with_volume(Volume::Linear(0.35)),
    ));
}

fn tick_spike(
    time: Res<Time>,
    mut frames: ResMut<FrameCounter>,
    mut materials: ResMut<Assets<SpikeMaterial>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    frames.0 += 1;
    for (_, mat) in materials.iter_mut() {
        mat.time = time.elapsed_secs();
    }
    if frames.0 == 10 {
        std::fs::create_dir_all("screenshots").ok();
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk("screenshots/spike.png"));
    }
    if frames.0 >= 25 {
        exit.write(AppExit::Success);
    }
}

fn main() {
    App::new()
        .add_plugins((
            DefaultPlugins.set(WindowPlugin {
                primary_window: Some(Window {
                    title: "NEON//BREACH Spike".into(),
                    resolution: (640, 480).into(),
                    ..default()
                }),
                ..default()
            }),
            Material2dPlugin::<SpikeMaterial>::default(),
        ))
        .init_resource::<FrameCounter>()
        .add_systems(Startup, setup_spike)
        .add_systems(Update, tick_spike)
        .run();
}

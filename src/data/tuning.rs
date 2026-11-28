//! Single source of truth for all simulation, combat, hacking, and rendering tunables (§15).

/// Core fixed simulation rate (Hz).
pub const SIM_HZ: f64 = 60.0;

/// Tile dimensions and spatial hash cell size in world pixels.
pub const TILE_SIZE: f32 = 48.0;
pub const SPATIAL_CELL_SIZE: f32 = 64.0;

/// Global pools & performance budgets (§13).
pub const MAX_PROJECTILES: usize = 400;
pub const MAX_PARTICLES: usize = 600;
pub const MAX_CONCURRENT_ENEMIES: usize = 24;

/// Player baseline (§15).
pub const PLAYER_MAX_HP: f32 = 100.0;
pub const PLAYER_RADIUS: f32 = 14.0;
pub const PLAYER_SPEED: f32 = 280.0;
pub const PLAYER_ACCEL: f32 = 2400.0;
pub const PLAYER_DECEL: f32 = 2800.0;
pub const PLAYER_DASH_DURATION: f32 = 0.18;
pub const PLAYER_DASH_SPEED: f32 = 520.0;
pub const PLAYER_DASH_COOLDOWN: f32 = 1.2;
pub const PLAYER_DASH_IFRAMES: f32 = 0.15;
pub const PLAYER_DASH_BUFFER_WINDOW: f32 = 0.12;
pub const PLAYER_DASH_NEAR_MISS_RADIUS: f32 = 40.0;
pub const PLAYER_DASH_NEAR_MISS_ENERGY: f32 = 8.0;
pub const PLAYER_POST_HIT_GRACE: f32 = 0.5;

/// Camera feel & trauma shake.
pub const CAMERA_FOLLOW_SPEED: f32 = 12.0;
pub const CAMERA_LOOK_AHEAD_FACTOR: f32 = 0.16;
pub const CAMERA_LOOK_AHEAD_MAX: f32 = 96.0;
pub const CAMERA_SHAKE_DECAY: f32 = 2.8;
pub const CAMERA_SHAKE_MAX_OFFSET: f32 = 14.0;
pub const CAMERA_SHAKE_HIT_TRAUMA: f32 = 0.35;
pub const CAMERA_SHAKE_KILL_TRAUMA: f32 = 0.20;
pub const CAMERA_SHAKE_EXPLOSION_TRAUMA: f32 = 0.55;
pub const CHROMATIC_SPIKE_HIT: f32 = 0.014;
pub const CHROMATIC_SPIKE_HACK: f32 = 0.009;
pub const CHROMATIC_DECAY_RATE: f32 = 0.04;

/// Energy, Trace, and Breach Mode (§4 / §15).
pub const ENERGY_MAX: f32 = 100.0;
pub const ENERGY_REGEN_PER_SEC: f32 = 6.0;
pub const ENERGY_REGEN_PAUSE_AFTER_HACK: f32 = 1.0;
pub const ENERGY_ORB_MIN: f32 = 3.0;
pub const ENERGY_ORB_MAX: f32 = 5.0;
pub const HACK_RANGE: f32 = 340.0;
pub const BREACH_TIME_SCALE: f32 = 0.15;
pub const BREACH_MAX_REAL_DURATION: f32 = 1.5;
pub const BREACH_COOLDOWN: f32 = 2.0;

pub const TRACE_MAX: f32 = 100.0;
pub const TRACE_THRESHOLD_DRONE: f32 = 50.0;
pub const TRACE_THRESHOLD_FIREWALL: f32 = 80.0;
pub const TRACE_FIREWALL_COST_MULT: f32 = 1.5;
pub const TRACE_DECAY_PER_SEC: f32 = 2.0;
pub const TRACE_COST_LOW: f32 = 8.0;
pub const TRACE_COST_MED: f32 = 12.0;
pub const TRACE_COST_HIGH: f32 = 15.0;

pub const HACK_COST_DOOR: f32 = 15.0;
pub const HACK_COST_CAMERA: f32 = 10.0;
pub const HACK_COST_TURRET: f32 = 25.0;
pub const HACK_COST_ENEMY_DISRUPT: f32 = 20.0;
pub const HACK_COST_ENEMY_CONTROL: f32 = 30.0;
pub const HACK_COST_ENEMY_OVERLOAD: f32 = 35.0;
pub const HACK_COST_ENVIRONMENT: f32 = 20.0;

pub const HACK_DUR_TURRET: f32 = 8.0;
pub const HACK_DUR_TURRET_OVERCLOCK: f32 = 4.0;
pub const HACK_DUR_TURRET_BURNOUT: f32 = 6.0;
pub const HACK_DUR_CAMERA_REVEAL: f32 = 10.0;
pub const HACK_DUR_CAMERA_DECOY: f32 = 6.0;
pub const HACK_DUR_CONTROL: f32 = 6.0;
pub const HACK_DUR_DISRUPT: f32 = 3.0;
pub const HACK_DUR_DOOR_LOCK: f32 = 12.0;
pub const HACK_DUR_OVERLOAD_FUSE: f32 = 1.2;
pub const OVERLOAD_BLAST_RADIUS: f32 = 135.0;
pub const OVERLOAD_BLAST_DAMAGE: f32 = 55.0;

pub const CHAIN_WINDOW_SECS: f32 = 3.0;
pub const CHAIN_MAX_LENGTH: u32 = 6;
pub const CHAIN_BONUS_PER_LINK: f32 = 0.10;
pub const CHAIN_TRACE_REDUCTION: f32 = 3.0;

/// Weapons (§15).
pub const WEAPON_SWAP_TIME: f32 = 0.15;

pub const PISTOL_DAMAGE: f32 = 14.0;
pub const PISTOL_FIRE_RATE: f32 = 4.5;
pub const PISTOL_PROJECTILE_SPEED: f32 = 900.0;
pub const PISTOL_CHARGE_TIME: f32 = 0.4;
pub const PISTOL_CHARGE_MULT: f32 = 2.0;
pub const PISTOL_CHARGE_PIERCE: u32 = 1;
pub const PISTOL_PROJECTILE_RADIUS: f32 = 5.0;
pub const PISTOL_PROJECTILE_LIFETIME: f32 = 1.4;

pub const SHOTGUN_PELLETS: u32 = 7;
pub const SHOTGUN_PELLET_DAMAGE: f32 = 6.0;
pub const SHOTGUN_FIRE_RATE: f32 = 1.0;
pub const SHOTGUN_SPREAD_DEG: f32 = 22.0;
pub const SHOTGUN_KNOCKBACK: f32 = 280.0;
pub const SHOTGUN_MAG_SIZE: u32 = 2;
pub const SHOTGUN_RELOAD_PER_SHELL: f32 = 0.6;
pub const SHOTGUN_PROJECTILE_SPEED: f32 = 760.0;

pub const SMG_DAMAGE: f32 = 6.0;
pub const SMG_FIRE_RATE: f32 = 14.0;
pub const SMG_HEAT_PER_SHOT: f32 = 0.04;
pub const SMG_HEAT_COOL_PER_SEC: f32 = 0.28;
pub const SMG_OVERHEAT_LOCK: f32 = 1.5;
pub const SMG_PERFECT_VENT_WINDOW: f32 = 0.25;
pub const SMG_PROJECTILE_SPEED: f32 = 860.0;

pub const LANCE_DAMAGE: f32 = 70.0;
pub const LANCE_BONUS_SHIELD_TURRET: f32 = 1.5;
pub const LANCE_BONUS_REVEALED: f32 = 1.25;
pub const LANCE_CHARGE_TIME: f32 = 0.6;
pub const LANCE_COOLDOWN: f32 = 1.4;
pub const LANCE_ENERGY_COST: f32 = 12.0;
pub const LANCE_RANGE: f32 = 950.0;

/// Boss (§15).
pub const BOSS_MAX_HP: f32 = 1500.0;
pub const BOSS_PHASE2_THRESHOLD: f32 = 0.66;
pub const BOSS_PHASE3_THRESHOLD: f32 = 0.33;
pub const BOSS_PROJECTILE_TELEGRAPH: f32 = 0.65;
pub const BOSS_AREA_TELEGRAPH: f32 = 1.05;
pub const EXTRACTION_COUNTDOWN_SECS: f32 = 20.0;

/// Economy / Data Fragments (§15).
pub const FRAG_KILL_MIN: u64 = 1;
pub const FRAG_KILL_MAX: u64 = 3;
pub const FRAG_HACK: u64 = 2;
pub const FRAG_ROOM_CLEAR: u64 = 5;
pub const FRAG_ELITE: u64 = 25;
pub const FRAG_BOSS: u64 = 150;
pub const FRAG_WIN_BONUS: u64 = 100;
pub const FRAG_DEATH_PAYOUT_RATIO: f32 = 0.5;

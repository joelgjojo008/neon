use serde::{Deserialize, Serialize};

/// Upgrade rarity tier (§8.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Cursed,
}

impl Rarity {
    /// Display tag shown on upgrade selection cards.
    pub fn label(self) -> &'static str {
        match self {
            Self::Common => "COMMON",
            Self::Uncommon => "UNCOMMON",
            Self::Rare => "RARE",
            Self::Cursed => "CURSED",
        }
    }

    /// Relative draw weight used during loot selection.
    pub fn weight(self) -> u32 {
        match self {
            Self::Common => 50,
            Self::Uncommon => 30,
            Self::Rare => 12,
            Self::Cursed => 8,
        }
    }
}

/// Logical category of an in-run upgrade (§8.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UpgradeCategory {
    Offense,
    DefenseMobility,
    Hacking,
    WeaponMod,
    Cursed,
}

impl UpgradeCategory {
    /// Short uppercase badge text for cards.
    pub fn label(self) -> &'static str {
        match self {
            Self::Offense => "OFFENSE",
            Self::DefenseMobility => "MOBILITY",
            Self::Hacking => "BREACH",
            Self::WeaponMod => "WEAPON MOD",
            Self::Cursed => "CORRUPTED",
        }
    }
}

/// Complete catalog of 28 distinct in-run upgrades across 5 categories (§8.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UpgradeId {
    // Offense (6)
    OverclockedCapacitor,
    RapidActuator,
    CritKernel,
    PiercingProtocol,
    ChainDetonator,
    ShieldBreaker,

    // Defense & Mobility (5)
    SubdermalPlating,
    PhaseThreading,
    NaniteSuture,
    ReactiveBarrier,
    KineticVector,

    // Hacking / System Breach (7)
    SignalAmplifier,
    ZeroDayExploit,
    NeuralRecycler,
    ExtendedOverclock,
    TraceScrubber,
    HyperThreading,
    ArcConduit,

    // Weapon Mods (5)
    TungstenSlug,
    CryogenicVent,
    TwinLance,
    PlasmaCapacitor,
    ShrapnelPayload,

    // Cursed / Risk-Reward (5)
    GlassDaemon,
    StaticOverdrive,
    VolatileThermal,
    BloodCompiler,
    SiphonCircuit,
}

/// Metadata for a single run upgrade module.
#[derive(Debug, Clone, Copy)]
pub struct UpgradeDef {
    pub id: UpgradeId,
    pub name: &'static str,
    pub category: UpgradeCategory,
    pub rarity: Rarity,
    pub description: &'static str,
    pub max_stacks: u8,
    pub pool_gated: bool,
}

const ALL_UPGRADES: &[UpgradeDef] = &[
    // --- Offense ---
    UpgradeDef {
        id: UpgradeId::OverclockedCapacitor,
        name: "OVERCLOCKED CAPACITOR",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Common,
        description: "+15% weapon damage across all archetypes.",
        max_stacks: 5,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::RapidActuator,
        name: "RAPID ACTUATOR",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Common,
        description: "+14% weapon fire rate.",
        max_stacks: 4,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::CritKernel,
        name: "CRIT KERNEL",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Uncommon,
        description: "+12% critical hit chance (2x shot damage).",
        max_stacks: 4,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::PiercingProtocol,
        name: "PIERCING PROTOCOL",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Uncommon,
        description: "+1 projectile penetration through targets.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::ChainDetonator,
        name: "CHAIN DETONATOR",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Rare,
        description: "Killed hostiles detonate in a 90px thermal blast (28 dmg).",
        max_stacks: 2,
        pool_gated: true,
    },
    UpgradeDef {
        id: UpgradeId::ShieldBreaker,
        name: "SHIELD BREAKER",
        category: UpgradeCategory::Offense,
        rarity: Rarity::Uncommon,
        description: "+35% damage vs enemy shields, turrets, and frontal armor.",
        max_stacks: 2,
        pool_gated: false,
    },
    // --- Defense & Mobility ---
    UpgradeDef {
        id: UpgradeId::SubdermalPlating,
        name: "SUBDERMAL PLATING",
        category: UpgradeCategory::DefenseMobility,
        rarity: Rarity::Common,
        description: "+25 max integrity and immediately restore 25 HP.",
        max_stacks: 4,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::PhaseThreading,
        name: "PHASE THREADING",
        category: UpgradeCategory::DefenseMobility,
        rarity: Rarity::Common,
        description: "-18% dash cooldown and +0.04s dash invulnerability.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::NaniteSuture,
        name: "NANITE SUTURE",
        category: UpgradeCategory::DefenseMobility,
        rarity: Rarity::Uncommon,
        description: "Restore +6 integrity per room cleared and +15% pickup value.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::ReactiveBarrier,
        name: "REACTIVE BARRIER",
        category: UpgradeCategory::DefenseMobility,
        rarity: Rarity::Rare,
        description: "Gain 30 energy shield entering each room.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::KineticVector,
        name: "KINETIC VECTOR",
        category: UpgradeCategory::DefenseMobility,
        rarity: Rarity::Common,
        description: "+12% movement speed and +25% dash near-miss energy.",
        max_stacks: 3,
        pool_gated: false,
    },
    // --- Hacking / Breach ---
    UpgradeDef {
        id: UpgradeId::SignalAmplifier,
        name: "SIGNAL AMPLIFIER",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Common,
        description: "+70px Breach range across walls and rooms.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::ZeroDayExploit,
        name: "ZERO-DAY EXPLOIT",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Uncommon,
        description: "-18% Breach energy costs.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::NeuralRecycler,
        name: "NEURAL RECYCLER",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Uncommon,
        description: "Refund +8 energy whenever a Breach Chain advances.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::ExtendedOverclock,
        name: "EXTENDED OVERCLOCK",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Uncommon,
        description: "+35% duration on hacked turrets, cameras, and enemy stuns.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::TraceScrubber,
        name: "TRACE SCRUBBER",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Common,
        description: "-25% Security Trace buildup per hack.",
        max_stacks: 3,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::HyperThreading,
        name: "HYPER-THREADING",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Rare,
        description: "Breach slow-mo lasts +0.6s longer and recharges 0.4s faster.",
        max_stacks: 2,
        pool_gated: true,
    },
    UpgradeDef {
        id: UpgradeId::ArcConduit,
        name: "ARC CONDUIT",
        category: UpgradeCategory::Hacking,
        rarity: Rarity::Rare,
        description: "Electric floor panels deal +40% damage and stagger hostiles.",
        max_stacks: 2,
        pool_gated: false,
    },
    // --- Weapon Mods ---
    UpgradeDef {
        id: UpgradeId::TungstenSlug,
        name: "TUNGSTEN SLUG",
        category: UpgradeCategory::WeaponMod,
        rarity: Rarity::Uncommon,
        description: "Scatter Shotgun fires a heavy piercing anti-armor slug.",
        max_stacks: 1,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::CryogenicVent,
        name: "CRYOGENIC VENT",
        category: UpgradeCategory::WeaponMod,
        rarity: Rarity::Uncommon,
        description: "Rapid SMG vents heat 35% faster and extends Overclock buff.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::TwinLance,
        name: "TWIN LANCE",
        category: UpgradeCategory::WeaponMod,
        rarity: Rarity::Rare,
        description: "Energy Lance projects twin converging beams per blast.",
        max_stacks: 1,
        pool_gated: true,
    },
    UpgradeDef {
        id: UpgradeId::PlasmaCapacitor,
        name: "PLASMA CAPACITOR",
        category: UpgradeCategory::WeaponMod,
        rarity: Rarity::Common,
        description: "-25% Pulse Pistol charge duration for rapid charged piercing.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::ShrapnelPayload,
        name: "SHRAPNEL PAYLOAD",
        category: UpgradeCategory::WeaponMod,
        rarity: Rarity::Uncommon,
        description: "+2 pellets per Shotgun blast and +25% weapon knockback.",
        max_stacks: 2,
        pool_gated: false,
    },
    // --- Cursed / Risk-Reward ---
    UpgradeDef {
        id: UpgradeId::GlassDaemon,
        name: "GLASS DAEMON",
        category: UpgradeCategory::Cursed,
        rarity: Rarity::Cursed,
        description: "CURSED: +45% weapon damage, -30 max integrity.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::StaticOverdrive,
        name: "STATIC OVERDRIVE",
        category: UpgradeCategory::Cursed,
        rarity: Rarity::Cursed,
        description: "CURSED: +6 energy/s regen & -20% hack costs, +30% Trace spike.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::VolatileThermal,
        name: "VOLATILE THERMAL",
        category: UpgradeCategory::Cursed,
        rarity: Rarity::Cursed,
        description: "CURSED: SMG overheat triggers 50-dmg shockwave; +0.4s lock time.",
        max_stacks: 1,
        pool_gated: true,
    },
    UpgradeDef {
        id: UpgradeId::BloodCompiler,
        name: "BLOOD COMPILER",
        category: UpgradeCategory::Cursed,
        rarity: Rarity::Cursed,
        description: "CURSED: Kills restore +2 integrity, -25% healing from kits.",
        max_stacks: 2,
        pool_gated: false,
    },
    UpgradeDef {
        id: UpgradeId::SiphonCircuit,
        name: "SIPHON CIRCUIT",
        category: UpgradeCategory::Cursed,
        rarity: Rarity::Cursed,
        description: "CURSED: +25% Data Fragments & -0.4s Breach CD, +20% damage taken.",
        max_stacks: 2,
        pool_gated: false,
    },
];

/// Returns the static catalog of all 28 run upgrade definitions.
pub fn all_upgrade_defs() -> &'static [UpgradeDef] {
    ALL_UPGRADES
}

impl UpgradeDef {
    /// Looks up the static definition for `id`.
    pub fn get(id: UpgradeId) -> &'static Self {
        ALL_UPGRADES
            .iter()
            .find(|def| def.id == id)
            .expect("Every UpgradeId variant must appear in ALL_UPGRADES")
    }
}

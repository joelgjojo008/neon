//! Upgrade data definitions (populated fully in Milestone 4).

use serde::{Deserialize, Serialize};

/// Upgrade rarity tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Cursed,
}

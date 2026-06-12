//! 终端虚拟宠物（对标 Claude Buddy）。
//!
//! Bones（物种/稀有度/属性/shiny）由种子确定性生成、不持久化；
//! Soul（孵化/改名/静音/隐藏/冷却）持久化到 `~/.atomcode/pet/state.json`。

pub mod identity;
pub mod rng;
pub mod species;
pub mod state;
pub mod stats;

/// 拼到用户标识后的固定种子串，保证「同一个你 = 同一只宠物」。
pub const SEED_SUFFIX: &str = "atomcode-pet-2026";

pub use identity::PetIdentity;
pub use species::Species;
pub use state::PetState;
pub use stats::{Rarity, Stats};

//! 宠物骨架（Bones）：由种子确定性生成，不持久化。

use crate::pet::rng::{seed_from, Mulberry32};
use crate::pet::species::{roll_name, roll_species, Species};
use crate::pet::stats::{roll_rarity, roll_stats, Rarity, Stats};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PetIdentity {
    pub species: Species,
    pub rarity: Rarity,
    pub shiny: bool,
    pub name: String,
    pub stats: Stats,
}

impl PetIdentity {
    /// 用一个 Mulberry32 流按固定顺序抽取，保证「同种子 = 同宠物」。
    /// 顺序：rarity → species → shiny → stats → name。
    pub fn generate(seed_str: &str) -> Self {
        let mut rng = Mulberry32::new(seed_from(seed_str));
        let rarity = roll_rarity(&mut rng);
        let species = roll_species(&mut rng);
        let shiny = rng.next_f64() < 0.01;
        let stats = roll_stats(&mut rng, rarity);
        let name = roll_name(&mut rng, species);
        Self { species, rarity, shiny, name, stats }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_yields_same_identity() {
        let a = PetIdentity::generate("user-abc-atomcode-pet-2026");
        let b = PetIdentity::generate("user-abc-atomcode-pet-2026");
        assert_eq!(a, b);
    }

    #[test]
    fn different_seeds_can_differ() {
        let a = PetIdentity::generate("user-aaa-atomcode-pet-2026");
        let b = PetIdentity::generate("user-zzz-atomcode-pet-2026");
        assert!(a != b);
    }

    #[test]
    fn shiny_rate_is_about_one_percent() {
        let n = 100_000;
        let shiny = (0..n)
            .filter(|i| PetIdentity::generate(&format!("seed-{i}")).shiny)
            .count();
        let rate = shiny as f64 / n as f64;
        assert!((rate - 0.01).abs() < 0.005, "shiny rate={rate}");
    }
}

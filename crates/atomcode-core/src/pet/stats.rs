//! 稀有度与五维属性。

use serde::{Deserialize, Serialize};

use crate::pet::rng::Mulberry32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

impl Rarity {
    pub fn stars(self) -> &'static str {
        match self {
            Rarity::Common => "★",
            Rarity::Uncommon => "★★",
            Rarity::Rare => "★★★",
            Rarity::Epic => "★★★★",
            Rarity::Legendary => "★★★★★",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Rarity::Common => "Common",
            Rarity::Uncommon => "Uncommon",
            Rarity::Rare => "Rare",
            Rarity::Epic => "Epic",
            Rarity::Legendary => "Legendary",
        }
    }

    fn stat_floor(self) -> u8 {
        match self {
            Rarity::Common => 0,
            Rarity::Uncommon => 20,
            Rarity::Rare => 40,
            Rarity::Epic => 55,
            Rarity::Legendary => 70,
        }
    }
}

/// 稀有度概率：Common60 / Uncommon25 / Rare10 / Epic4 / Legendary1。
pub fn roll_rarity(rng: &mut Mulberry32) -> Rarity {
    let r = rng.next_f64();
    if r < 0.60 {
        Rarity::Common
    } else if r < 0.85 {
        Rarity::Uncommon
    } else if r < 0.95 {
        Rarity::Rare
    } else if r < 0.99 {
        Rarity::Epic
    } else {
        Rarity::Legendary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stats {
    pub debug: u8,
    pub patience: u8,
    pub chaos: u8,
    pub wisdom: u8,
    pub snark: u8,
}

/// 生成五维属性：先按稀有度下限铺底，再钦定一个「高峰」(>=90) 和一个「低谷」(<=15)。
/// 抽取顺序固定，保证确定性。
pub fn roll_stats(rng: &mut Mulberry32, rarity: Rarity) -> Stats {
    let floor = rarity.stat_floor();
    let span = (100 - floor) as f64;
    let mut v = [0u8; 5];
    for slot in v.iter_mut() {
        *slot = floor + (rng.next_f64() * (span + 1.0)).floor() as u8;
    }
    let peak = (rng.next_f64() * 5.0) as usize;
    v[peak] = 90 + (rng.next_f64() * 11.0) as u8; // 90..=100
    let mut valley = (rng.next_f64() * 5.0) as usize;
    if valley == peak {
        valley = (valley + 1) % 5;
    }
    v[valley] = (rng.next_f64() * 16.0) as u8; // 0..=15
    Stats {
        debug: v[0].min(100),     // 防御性兜底，正常路径不会超 100
        patience: v[1].min(100),  // 防御性兜底，正常路径不会超 100
        chaos: v[2].min(100),     // 防御性兜底，正常路径不会超 100
        wisdom: v[3].min(100),    // 防御性兜底，正常路径不会超 100
        snark: v[4].min(100),     // 防御性兜底，正常路径不会超 100
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::rng::Mulberry32;

    #[test]
    fn rarity_distribution_is_within_tolerance() {
        let mut counts = [0u32; 5]; // Common..Legendary
        let n = 200_000;
        for i in 0..n {
            let mut rng = Mulberry32::new(i);
            let idx = match roll_rarity(&mut rng) {
                Rarity::Common => 0,
                Rarity::Uncommon => 1,
                Rarity::Rare => 2,
                Rarity::Epic => 3,
                Rarity::Legendary => 4,
            };
            counts[idx] += 1;
        }
        let pct = |c: u32| c as f64 / n as f64;
        assert!((pct(counts[0]) - 0.60).abs() < 0.02, "common={}", pct(counts[0]));
        assert!((pct(counts[1]) - 0.25).abs() < 0.02, "uncommon={}", pct(counts[1]));
        assert!((pct(counts[2]) - 0.10).abs() < 0.015, "rare={}", pct(counts[2]));
        assert!((pct(counts[3]) - 0.04).abs() < 0.01, "epic={}", pct(counts[3]));
        assert!((pct(counts[4]) - 0.01).abs() < 0.005, "legendary={}", pct(counts[4]));
    }

    #[test]
    fn stats_respect_rarity_floor_and_have_peak_valley() {
        for (rarity, floor) in [
            (Rarity::Common, 0u8),
            (Rarity::Uncommon, 20),
            (Rarity::Rare, 40),
            (Rarity::Epic, 55),
            (Rarity::Legendary, 70),
        ] {
            let mut rng = Mulberry32::new(42);
            let s = roll_stats(&mut rng, rarity);
            let arr = [s.debug, s.patience, s.chaos, s.wisdom, s.snark];
            assert!(arr.iter().any(|&v| v >= 90), "{rarity:?} should have peak>=90: {arr:?}");
            assert!(arr.iter().any(|&v| v <= 15), "{rarity:?} should have valley<=15: {arr:?}");
            assert!(arr.iter().all(|&v| v <= 100), "{rarity:?} over 100: {arr:?}");
            // 除 valley 外的 4 个槽都应 >= floor（peak>=90>=floor，其余铺底>=floor）
            assert!(arr.iter().filter(|&&v| v >= floor).count() >= 4, "{rarity:?} floor={floor}: {arr:?}");
        }
    }

    #[test]
    fn stats_are_deterministic() {
        let mut a = Mulberry32::new(7);
        let mut b = Mulberry32::new(7);
        assert_eq!(roll_stats(&mut a, Rarity::Rare), roll_stats(&mut b, Rarity::Rare));
    }
}

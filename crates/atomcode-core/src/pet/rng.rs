//! 确定性伪随机源（对标 Claude Buddy 的 Mulberry32）。

use sha2::{Digest, Sha256};

/// Mulberry32 PRNG —— 32-bit 状态、确定性、跨平台一致。
#[derive(Debug)]
pub struct Mulberry32 {
    state: u32,
}

impl Mulberry32 {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    pub fn next_u32(&mut self) -> u32 {
        self.state = self.state.wrapping_add(0x6D2B_79F5);
        let mut z = self.state;
        z = (z ^ (z >> 15)).wrapping_mul(z | 1);
        z ^= z.wrapping_add((z ^ (z >> 7)).wrapping_mul(z | 61));
        z ^ (z >> 14)
    }

    /// 返回 [0.0, 1.0) 区间的浮点。
    ///
    /// 精度约 2⁻³²；u32 全部取值均可精确表示为 f64，无舍入误差。
    pub fn next_f64(&mut self) -> f64 {
        (self.next_u32() as f64) / (u32::MAX as f64 + 1.0)
    }
}

/// 把任意稳定标识（user_id 或 anon_id + 种子串）哈希成 u32 种子。
pub fn seed_from(id: &str) -> u32 {
    let digest = Sha256::digest(id.as_bytes());
    u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mulberry32_is_deterministic() {
        let mut a = Mulberry32::new(12345);
        let mut b = Mulberry32::new(12345);
        let sa: Vec<u32> = (0..5).map(|_| a.next_u32()).collect();
        let sb: Vec<u32> = (0..5).map(|_| b.next_u32()).collect();
        assert_eq!(sa, sb);
    }

    #[test]
    fn mulberry32_matches_reference() {
        // seed=12345 前 5 个输出，由独立 Python 参考实现验证。
        let expected = [4207900869, 1317490944, 2079646450, 3513001552, 2187978186];
        let mut r = Mulberry32::new(12345);
        for e in expected {
            assert_eq!(r.next_u32(), e);
        }
    }

    #[test]
    fn mulberry32_different_seeds_differ() {
        let mut a = Mulberry32::new(1);
        let mut b = Mulberry32::new(2);
        assert_ne!(a.next_u32(), b.next_u32());
    }

    #[test]
    fn next_f64_in_unit_range() {
        let mut r = Mulberry32::new(999);
        for _ in 0..1000 {
            let f = r.next_f64();
            assert!((0.0..1.0).contains(&f), "f={f}");
        }
    }

    #[test]
    fn seed_from_is_stable_and_distinct() {
        // SHA-256("user-123") 前 4 字节小端 = 3754352380（独立 Python 验证）。
        assert_eq!(seed_from("user-123"), 3754352380u32);
        assert_eq!(seed_from("user-123"), seed_from("user-123"));
        assert_ne!(seed_from("user-123"), seed_from("user-456"));
    }
}

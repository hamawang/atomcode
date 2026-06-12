//! 终端虚拟宠物（对标 Claude Buddy）。
//!
//! Bones（物种/稀有度/属性/shiny）由种子确定性生成、不持久化；
//! Soul（孵化/改名/静音/隐藏/冷却）持久化到 `~/.atomcode/pet/state.json`。

pub mod identity;
pub mod rng;
pub mod soul;
pub mod species;
pub mod state;
pub mod stats;

/// 拼到用户标识后的固定种子串，保证「同一个你 = 同一只宠物」。
pub const SEED_SUFFIX: &str = "atomcode-pet-2026";

pub use identity::PetIdentity;
pub use soul::PetEvent;
pub use species::Species;
pub use state::PetState;
pub use stats::{Rarity, Stats};

use std::path::PathBuf;

use uuid::Uuid;

/// 宠物聚合：骨架 + 灵魂 + 状态文件路径。
#[derive(Debug, Clone)]
pub struct Pet {
    pub identity: PetIdentity,
    pub state: PetState,
    pub state_path: PathBuf,
}

impl Pet {
    /// 加载或初始化。已登录用 user_id 作种子；未登录生成并持久化 anon_id。
    /// 任何持久化错误都被吞掉（宠物永不阻断主流程）。
    pub fn load_or_init(user_id: Option<&str>, state_path: PathBuf) -> Self {
        let mut state = PetState::load(&state_path);

        let seed_basis = match user_id {
            Some(uid) if !uid.is_empty() => uid.to_string(),
            _ => {
                if state.anon_id.as_deref().unwrap_or("").is_empty() {
                    state.anon_id = Some(Uuid::new_v4().to_string());
                    let _ = state.save(&state_path);
                }
                state.anon_id.clone().unwrap_or_default()
            }
        };

        let identity = PetIdentity::generate(&format!("{seed_basis}{SEED_SUFFIX}"));
        Self { identity, state, state_path }
    }

    /// 当前显示名：custom_name 优先，否则种子默认名。
    pub fn display_name(&self) -> &str {
        self.state.custom_name.as_deref().unwrap_or(&self.identity.name)
    }

    /// 保存灵魂状态（吞错）。
    pub fn save(&self) {
        let _ = self.state.save(&self.state_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn logged_in_uses_user_id_seed() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("state.json");
        let pet = Pet::load_or_init(Some("user-xyz"), path);
        let expected = PetIdentity::generate(&format!("user-xyz{SEED_SUFFIX}"));
        assert_eq!(pet.identity, expected);
    }

    #[test]
    fn anonymous_generates_and_reuses_anon_id() {
        let dir = tempdir().unwrap();
        let path = dir.path().join("state.json");
        let first = Pet::load_or_init(None, path.clone());
        let anon = first.state.anon_id.clone().expect("anon_id persisted");
        assert!(!anon.is_empty());

        let second = Pet::load_or_init(None, path);
        assert_eq!(second.state.anon_id.as_deref(), Some(anon.as_str()));
        assert_eq!(first.identity, second.identity);
    }
}

//! 终端宠物的 tuix 侧纯逻辑：视图、卡片渲染、子命令解析、节流、帧推进。
//! 不依赖渲染器类型，全部可纯单测。

#[allow(unused_imports)]
use atomcode_core::pet::PetIdentity;

/// 状态栏微缩视图（由 `UiState::pet_view` 构造，喂给 `StatusLine.pet`）。
#[derive(Debug, Clone)]
pub struct PetView {
    pub face: String,
    pub name: String,
    pub mood: char,
    pub shiny: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PetSubcommand {
    Card,
    Pet,
    Name(String),
    Mute,
    Unmute,
    Off,
    On,
}

/// 解析 `/pet <sub> [args]` 的参数段（`arg` 已不含 `/pet`）。
pub fn parse_pet_subcommand(arg: &str) -> PetSubcommand {
    let trimmed = arg.trim();
    let mut it = trimmed.splitn(2, char::is_whitespace);
    let head = it.next().unwrap_or("").to_ascii_lowercase();
    let rest = it.next().unwrap_or("").trim();
    match head.as_str() {
        "" | "card" => PetSubcommand::Card,
        "pet" => PetSubcommand::Pet,
        "name" => PetSubcommand::Name(rest.to_string()),
        "mute" => PetSubcommand::Mute,
        "unmute" => PetSubcommand::Unmute,
        "off" | "hide" => PetSubcommand::Off,
        "on" | "show" => PetSubcommand::On,
        _ => PetSubcommand::Card,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_subcommands() {
        assert_eq!(parse_pet_subcommand(""), PetSubcommand::Card);
        assert_eq!(parse_pet_subcommand("card"), PetSubcommand::Card);
        assert_eq!(parse_pet_subcommand("pet"), PetSubcommand::Pet);
        assert_eq!(parse_pet_subcommand("MUTE"), PetSubcommand::Mute);
        assert_eq!(parse_pet_subcommand("unmute"), PetSubcommand::Unmute);
        assert_eq!(parse_pet_subcommand("off"), PetSubcommand::Off);
        assert_eq!(parse_pet_subcommand("on"), PetSubcommand::On);
        assert_eq!(parse_pet_subcommand("name 阿龟"), PetSubcommand::Name("阿龟".into()));
        assert_eq!(parse_pet_subcommand("name   "), PetSubcommand::Name("".into()));
        assert_eq!(parse_pet_subcommand("wat"), PetSubcommand::Card);
    }
}

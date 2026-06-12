//! 终端宠物的 tuix 侧纯逻辑：视图、卡片渲染、子命令解析、节流、帧推进。
//! 不依赖渲染器类型，全部可纯单测。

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

use atomcode_core::pet::Species;

/// 节流判定：冷却未过返回 false；否则按 `roll < event_prob` 决定。
/// `last_remark_at`/`now` 为 unix 秒，`last=0` 视为从未冒泡。
pub fn should_remark(
    last_remark_at: i64,
    now: i64,
    cooldown_secs: u64,
    roll: f64,
    event_prob: f64,
) -> bool {
    if last_remark_at != 0 && now.saturating_sub(last_remark_at) < cooldown_secs as i64 {
        return false;
    }
    roll < event_prob
}

/// 综合判定是否冒泡：静音直接否，否则走节流。
pub fn remark_allowed(
    muted: bool,
    last_remark_at: i64,
    now: i64,
    cooldown_secs: u64,
    roll: f64,
    event_prob: f64,
) -> bool {
    if muted {
        return false;
    }
    should_remark(last_remark_at, now, cooldown_secs, roll, event_prob)
}

/// 各事件的冒泡基础概率。
pub fn event_probability(event: atomcode_core::pet::PetEvent) -> f64 {
    use atomcode_core::pet::PetEvent::*;
    match event {
        Hatch => 1.0,
        Petted => 1.0,
        ToolError => 0.6,
        TurnComplete => 0.3,
        Milestone => 0.5,
    }
}

/// 帧索引推进（空帧安全）。
pub fn advance_frame(cur: usize, len: usize) -> usize {
    if len == 0 {
        0
    } else {
        (cur + 1) % len
    }
}

/// 选择状态栏当前脸：无 unicode 用 ascii_glyph，否则用空闲帧。
pub fn select_face(species: Species, frame: usize, unicode: bool) -> String {
    if !unicode {
        return species.ascii_glyph().to_string();
    }
    let frames = species.idle_frames();
    if frames.is_empty() {
        return species.glyph().to_string();
    }
    frames[frame % frames.len()].to_string()
}

/// 渲染 `/pet card` 全身卡片（纯文本，调用方负责 render）。
/// 所有行用 `display_width` 计宽对齐，左右都有闭合边框；标题作为框内第一行，
/// 避免动态宽度标题挤进顶边框、CJK 名字加剧右侧错位。
pub fn render_pet_card(id: &PetIdentity, display_name: &str, _unicode: bool) -> String {
    let shiny_tag = if id.shiny { " ✨SHINY" } else { "" };
    // 收集所有内容行（不含边框）。
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!("{display_name}  {} {}{shiny_tag}", id.rarity.label(), id.rarity.stars()));
    lines.push(String::new()); // 标题与 art 间空行
    for l in id.species.full_art().lines() {
        lines.push(l.to_string());
    }
    lines.push(String::new());
    lines.push(stat_line("Debug", id.stats.debug));
    lines.push(stat_line("Patience", id.stats.patience));
    lines.push(stat_line("Chaos", id.stats.chaos));
    lines.push(stat_line("Wisdom", id.stats.wisdom));
    lines.push(stat_line("Snark", id.stats.snark));

    let inner = lines
        .iter()
        .map(|l| crate::width::display_width(l))
        .max()
        .unwrap_or(0);
    let mut out = String::new();
    out.push('┌');
    out.push_str(&"─".repeat(inner + 2));
    out.push('┐');
    out.push('\n');
    for l in &lines {
        let pad = inner - crate::width::display_width(l);
        out.push_str(&format!("│ {l}{} │\n", " ".repeat(pad)));
    }
    out.push('└');
    out.push_str(&"─".repeat(inner + 2));
    out.push('┘');
    out
}

fn stat_line(label: &str, v: u8) -> String {
    let filled = (v as usize / 10).min(10);
    let empty = 10 - filled;
    format!("{label:<9} {}{} {v}", "█".repeat(filled), "░".repeat(empty))
}

#[cfg(test)]
mod tests {
    use super::*;
    use atomcode_core::pet::{PetIdentity, Rarity, Species, Stats};

    fn rare_cat() -> PetIdentity {
        PetIdentity {
            species: Species::Cat,
            rarity: Rarity::Rare,
            shiny: true,
            name: "喵喵".into(),
            stats: Stats { debug: 82, patience: 40, chaos: 12, wisdom: 67, snark: 55 },
        }
    }

    #[test]
    fn card_contains_name_rarity_and_stats() {
        let card = render_pet_card(&rare_cat(), "喵喵", true);
        assert!(card.contains("喵喵"));
        assert!(card.contains("Rare"));
        assert!(card.contains("★★★"));
        assert!(card.contains("82"));
        assert!(card.contains("SHINY"));
        assert!(card.contains("Debug"));
    }

    #[test]
    fn card_lines_are_aligned() {
        let card = render_pet_card(&rare_cat(), "喵喵", true);
        let rows: Vec<&str> = card.lines().collect();
        assert!(rows.len() >= 3, "卡片至少应有顶边、内容、底边");
        // 顶边与底边宽度相等。
        let top_w = crate::width::display_width(rows[0]);
        let bottom_w = crate::width::display_width(rows[rows.len() - 1]);
        assert_eq!(top_w, bottom_w, "顶边与底边宽度应相等");
        // 除首尾边框行外，每行 display_width 相等（闭合对齐）。
        let inner_rows = &rows[1..rows.len() - 1];
        let first = crate::width::display_width(inner_rows[0]);
        for (i, r) in inner_rows.iter().enumerate() {
            assert_eq!(
                crate::width::display_width(r),
                first,
                "内容行 {i} 宽度不一致: {r:?}"
            );
        }
        // 内容行宽度应与顶/底边一致（边框闭合）。
        assert_eq!(first, top_w, "内容行宽度应与边框宽度一致");
    }

    #[test]
    fn should_remark_respects_cooldown_and_probability() {
        assert!(!should_remark(1000, 1100, 180, 0.0, 1.0));
        assert!(should_remark(1000, 2000, 180, 0.1, 0.5));
        assert!(!should_remark(1000, 2000, 180, 0.9, 0.5));
        assert!(should_remark(0, 100, 180, 0.0, 1.0));
    }

    #[test]
    fn advance_frame_wraps() {
        assert_eq!(advance_frame(0, 3), 1);
        assert_eq!(advance_frame(2, 3), 0);
        assert_eq!(advance_frame(5, 0), 0);
    }

    #[test]
    fn select_face_uses_ascii_when_no_unicode() {
        let f = select_face(Species::Cat, 0, false);
        assert_eq!(f, Species::Cat.ascii_glyph());
        assert!(f.is_ascii());
    }

    #[test]
    fn select_face_uses_idle_frames_with_unicode() {
        let f = select_face(Species::Turtle, 1, true);
        let frames = Species::Turtle.idle_frames();
        assert_eq!(f, frames[1 % frames.len()]);
    }

    #[test]
    fn muted_pet_never_remarks() {
        assert!(!remark_allowed(true, 0, 100, 180, 0.0, 1.0));
        assert!(remark_allowed(false, 0, 100, 180, 0.0, 1.0));
    }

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

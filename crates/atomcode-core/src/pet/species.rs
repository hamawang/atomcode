//! 物种表与外观资产。

use serde::{Deserialize, Serialize};

use crate::pet::rng::Mulberry32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Species {
    Cat,
    Dog,
    Duck,
    Penguin,
    Turtle,
    Rabbit,
    Octopus,
    Dragon,
    Robot,
    Capybara,
}

pub const ALL_SPECIES: [Species; 10] = [
    Species::Cat,
    Species::Dog,
    Species::Duck,
    Species::Penguin,
    Species::Turtle,
    Species::Rabbit,
    Species::Octopus,
    Species::Dragon,
    Species::Robot,
    Species::Capybara,
];

impl Species {
    pub fn label(self) -> &'static str {
        match self {
            Species::Cat => "猫",
            Species::Dog => "狗",
            Species::Duck => "鸭",
            Species::Penguin => "企鹅",
            Species::Turtle => "乌龟",
            Species::Rabbit => "兔子",
            Species::Octopus => "章鱼",
            Species::Dragon => "龙",
            Species::Robot => "机器人",
            Species::Capybara => "水豚",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Species::Cat => "(=^·^=)",
            Species::Dog => "(•ᴥ•)",
            Species::Duck => "(·ε·)>",
            Species::Penguin => "(•⊙•)",
            Species::Turtle => "(·ᴗ·)🐢",
            Species::Rabbit => "(•ㅅ•)",
            Species::Octopus => "(°⌒°)",
            Species::Dragon => "(•ᗝ•)",
            Species::Robot => "[•‿•]",
            Species::Capybara => "(ᵔᴥᵔ)",
        }
    }

    pub fn ascii_glyph(self) -> &'static str {
        match self {
            Species::Cat => "(=^.^=)",
            Species::Dog => "(U.U)",
            Species::Duck => "(.v.)>",
            Species::Penguin => "(.O.)",
            Species::Turtle => "(o_o)",
            Species::Rabbit => "(:.:)",
            Species::Octopus => "(~_~)",
            Species::Dragon => "(>w<)",
            Species::Robot => "[o_o]",
            Species::Capybara => "(-.-)",
        }
    }

    pub fn idle_frames(self) -> &'static [&'static str] {
        match self {
            Species::Cat => &["(=^·^=)", "(=-·-=)", "(=^·^=)"],
            Species::Dog => &["(•ᴥ•)", "(-ᴥ-)"],
            Species::Duck => &["(·ε·)>", "(·ε·)~"],
            Species::Penguin => &["(•⊙•)", "(-⊙-)"],
            Species::Turtle => &["(·ᴗ·)🐢", "(-ᴗ-)🐢", "(·ᴗ·)🐢"],
            Species::Rabbit => &["(•ㅅ•)", "(-ㅅ-)"],
            Species::Octopus => &["(°⌒°)", "(-⌒-)"],
            Species::Dragon => &["(•ᗝ•)", "(-ᗝ-)"],
            Species::Robot => &["[•‿•]", "[-‿-]"],
            Species::Capybara => &["(ᵔᴥᵔ)", "(-ᴥ-)"],
        }
    }

    pub fn full_art(self) -> &'static str {
        match self {
            Species::Cat => {
                " /\\_/\\\n( o.o )\n > ^ <\n /   \\\n(_____)"
            }
            Species::Dog => " /^ ^\\\n( o.o )\n  > <\n /   \\",
            Species::Duck => "  _\n <(o )___\n  ( ._> /\n   `---'",
            Species::Penguin => "  .--.\n ( oo )\n /`-- '\\\n(______)",
            Species::Turtle => {
                "    _____\n  /       \\   ~\n |  o   o  |\n  \\   ▾   /\n ___\\____/___"
            }
            Species::Rabbit => " (\\_/)\n ( o.o )\n / >❤   ",
            Species::Octopus => "  ___\n ( o o )\n  \\~~~/\n  /|||\\",
            Species::Dragon => "   /\\___/\\\n  ( o   o )\n  (  =^=  )\n   )     (",
            Species::Robot => " [#####]\n [ o o ]\n [  _  ]\n /|___|\\",
            Species::Capybara => "  (\\__/)\n ( •ᴥ• )\n /      \\\n(________)",
        }
    }

    pub fn names(self) -> &'static [&'static str] {
        match self {
            Species::Cat => &["喵喵", "煤球", "橘子", "奶盖", "胖虎"],
            Species::Dog => &["旺财", "豆豆", "团子", "可乐"],
            Species::Duck => &["嘎嘎", "黄黄", "唐老", "扁扁"],
            Species::Penguin => &["企企", "波波", "冰糖", "南南"],
            Species::Turtle => &["小龟", "乌墨", "壳壳", "慢慢", "青团"],
            Species::Rabbit => &["白白", "跳跳", "月饼", "棉花"],
            Species::Octopus => &["八爪", "墨墨", "吸盘", "汪洋"],
            Species::Dragon => &["小龙", "赤焰", "云鳞", "苍穹"],
            Species::Robot => &["铁蛋", "01号", "螺丝", "灯灯"],
            Species::Capybara => &["卡皮", "豚豚", "温泉", "佛系"],
        }
    }
}

pub fn roll_species(rng: &mut Mulberry32) -> Species {
    let idx = (rng.next_f64() * ALL_SPECIES.len() as f64) as usize % ALL_SPECIES.len();
    ALL_SPECIES[idx]
}

pub fn roll_name(rng: &mut Mulberry32, species: Species) -> String {
    let pool = species.names();
    let idx = (rng.next_f64() * pool.len() as f64) as usize % pool.len();
    pool[idx].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::rng::Mulberry32;

    #[test]
    fn all_species_have_nonempty_assets() {
        for sp in ALL_SPECIES {
            assert!(!sp.glyph().is_empty(), "{sp:?} glyph");
            assert!(!sp.ascii_glyph().is_empty(), "{sp:?} ascii_glyph");
            assert!(
                sp.idle_frames().len() >= 2,
                "{sp:?} idle_frames must have >= 2 frames"
            );
            assert!(!sp.full_art().trim().is_empty(), "{sp:?} full_art");
            assert!(sp.names().len() >= 4, "{sp:?} names");
        }
    }

    #[test]
    fn roll_species_stays_in_table() {
        for i in 0..1000 {
            let mut rng = Mulberry32::new(i);
            let sp = roll_species(&mut rng);
            assert!(ALL_SPECIES.contains(&sp));
        }
    }

    #[test]
    fn roll_name_is_deterministic_and_from_pool() {
        let mut a = Mulberry32::new(5);
        let mut b = Mulberry32::new(5);
        let na = roll_name(&mut a, Species::Turtle);
        let nb = roll_name(&mut b, Species::Turtle);
        assert_eq!(na, nb);
        assert!(Species::Turtle.names().contains(&na.as_str()));
    }
}

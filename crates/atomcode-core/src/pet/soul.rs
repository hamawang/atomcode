//! 宠物灵魂（Soul）：个性化短评的 prompt 构造、本地回退短语库、LLM 调用。

use anyhow::Result;
use futures::StreamExt;

use crate::conversation::message::{Message, Role};
use crate::pet::identity::PetIdentity;
use crate::provider::LlmProvider;
use crate::stream::StreamEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PetEvent {
    Hatch,
    TurnComplete,
    ToolError,
    Milestone,
    Petted,
}

impl PetEvent {
    fn describe(self) -> &'static str {
        match self {
            PetEvent::Hatch => "你刚刚孵化破壳而出",
            PetEvent::TurnComplete => "主人刚完成了一轮编码任务",
            PetEvent::ToolError => "主人的命令/工具刚报了个错",
            PetEvent::Milestone => "主人已经连续编码了很久",
            PetEvent::Petted => "主人正在摸你",
        }
    }
}

/// 灵魂系统提示：约束输出为一句简短、符合个性的中文短评。
pub const SOUL_SYSTEM_PROMPT: &str = "你是终端里的一只虚拟宠物。请只用一句话（不超过20个汉字）做出符合你性格的简短反应，俏皮、不啰嗦、不要解释、不要加引号。";

/// 找出最高/最低属性名，用于刻画性格。
fn peak_valley(id: &PetIdentity) -> (&'static str, &'static str) {
    let arr = [
        ("调试", id.stats.debug),
        ("耐心", id.stats.patience),
        ("混沌", id.stats.chaos),
        ("智慧", id.stats.wisdom),
        ("毒舌", id.stats.snark),
    ];
    let peak = arr.iter().max_by_key(|(_, v)| *v).unwrap().0;
    let valley = arr.iter().min_by_key(|(_, v)| *v).unwrap().0;
    (peak, valley)
}

pub fn build_remark_prompt(id: &PetIdentity, name: &str, event: PetEvent) -> String {
    let (peak, valley) = peak_valley(id);
    format!(
        "你是一只叫「{name}」的{species}（稀有度：{rarity}）。\
         你最突出的特质是「{peak}」，最弱的是「{valley}」。\
         现在的情景：{ctx}。请按你的性格说一句话。",
        species = id.species.label(),
        rarity = id.rarity.label(),
        ctx = event.describe(),
    )
}

/// 截断到 30 个字符并去首尾空白。
pub fn truncate_remark(s: &str) -> String {
    s.trim().chars().take(30).collect()
}

/// 本地回退短语库：LLM 不可用时保证宠物永远有话说。
/// 按「毒舌」属性高低在两套语气间选择，再按事件取词。
pub fn fallback_remark(id: &PetIdentity, event: PetEvent) -> &'static str {
    let snarky = id.stats.snark >= 50;
    match (event, snarky) {
        (PetEvent::Hatch, _) => "哈喽，我出壳啦～",
        (PetEvent::TurnComplete, false) => "干得漂亮，主人～",
        (PetEvent::TurnComplete, true) => "勉强算你过关。",
        (PetEvent::ToolError, false) => "没事，再试一次嘛。",
        (PetEvent::ToolError, true) => "哎呀，又翻车了？",
        (PetEvent::Milestone, false) => "歇会儿吧，喝口水。",
        (PetEvent::Milestone, true) => "卷王，你还好吗？",
        (PetEvent::Petted, false) => "嘿嘿，好舒服～",
        (PetEvent::Petted, true) => "摸够了没有啊。",
    }
}

/// 调 LLM 生成一句灵魂短评；任何失败/空输出都回退本地短语库。
/// 永不返回 Err —— 宠物永远有话说。
pub async fn generate_remark(
    provider: &dyn LlmProvider,
    id: &PetIdentity,
    name: &str,
    event: PetEvent,
) -> String {
    let messages = vec![
        Message::new(Role::System, SOUL_SYSTEM_PROMPT),
        Message::new(Role::User, build_remark_prompt(id, name, event)),
    ];
    match collect_text(provider, &messages).await {
        Ok(text) if !text.trim().is_empty() => truncate_remark(&text),
        _ => fallback_remark(id, event).to_string(),
    }
}

/// 消费 chat_stream，累加 Delta 文本；遇 Error 返回 Err，遇 Done 收尾。
async fn collect_text(provider: &dyn LlmProvider, messages: &[Message]) -> Result<String> {
    let mut stream = provider.chat_stream(messages, None)?;
    let mut out = String::new();
    while let Some(ev) = stream.next().await {
        match ev? {
            StreamEvent::Delta(s) => out.push_str(&s),
            StreamEvent::Done { .. } => break,
            StreamEvent::Error(e) => return Err(anyhow::anyhow!(e)),
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pet::PetIdentity;
    use crate::provider::LlmProvider;
    use crate::conversation::message::Message;
    use crate::stream::StreamEvent;
    use crate::tool::ToolDef;
    use anyhow::Result;
    use futures::Stream;
    use std::pin::Pin;

    struct FakeProvider {
        events: Vec<StreamEvent>,
    }

    #[async_trait::async_trait]
    impl LlmProvider for FakeProvider {
        fn chat_stream(
            &self,
            _messages: &[Message],
            _tools: Option<&[ToolDef]>,
        ) -> Result<Pin<Box<dyn Stream<Item = Result<StreamEvent>> + Send>>> {
            let evs: Vec<Result<StreamEvent>> = self.events.iter().cloned().map(Ok).collect();
            Ok(Box::pin(futures::stream::iter(evs)))
        }
        fn model_name(&self) -> &str {
            "fake"
        }
    }

    #[tokio::test]
    async fn generate_remark_uses_llm_text_when_available() {
        let provider = FakeProvider {
            events: vec![
                StreamEvent::Delta("喵～".into()),
                StreamEvent::Delta("收工！".into()),
                StreamEvent::Done { truncated: false },
            ],
        };
        let r = generate_remark(&provider, &id(), "喵喵", PetEvent::TurnComplete).await;
        assert_eq!(r, "喵～收工！");
    }

    #[tokio::test]
    async fn generate_remark_falls_back_on_error() {
        let provider = FakeProvider {
            events: vec![StreamEvent::Error("boom".into())],
        };
        let r = generate_remark(&provider, &id(), "喵喵", PetEvent::ToolError).await;
        assert_eq!(r, fallback_remark(&id(), PetEvent::ToolError));
    }

    #[tokio::test]
    async fn generate_remark_falls_back_on_empty() {
        let provider = FakeProvider {
            events: vec![StreamEvent::Done { truncated: false }],
        };
        let r = generate_remark(&provider, &id(), "喵喵", PetEvent::Petted).await;
        assert_eq!(r, fallback_remark(&id(), PetEvent::Petted));
    }

    fn id() -> PetIdentity {
        PetIdentity::generate("fixture-atomcode-pet-2026")
    }

    #[test]
    fn fallback_remark_is_nonempty_and_short() {
        for ev in [
            PetEvent::Hatch,
            PetEvent::TurnComplete,
            PetEvent::ToolError,
            PetEvent::Milestone,
            PetEvent::Petted,
        ] {
            let r = fallback_remark(&id(), ev);
            assert!(!r.trim().is_empty(), "{ev:?} empty");
            assert!(r.chars().count() <= 30, "{ev:?} too long: {r}");
        }
    }

    #[test]
    fn prompt_mentions_species_and_event() {
        let p = build_remark_prompt(&id(), "小龟", PetEvent::ToolError);
        assert!(p.contains(id().species.label()));
        assert!(p.contains("小龟"));
        assert!(!p.is_empty());
    }

    #[test]
    fn truncate_remark_caps_length() {
        let long = "嗯".repeat(100);
        assert_eq!(truncate_remark(&long).chars().count(), 30);
        assert_eq!(truncate_remark("  你好  "), "你好");
    }
}

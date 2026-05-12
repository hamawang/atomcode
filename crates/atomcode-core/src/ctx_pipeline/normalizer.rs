//! Normalizer — pipeline stage ①，把工具输出做 deterministic 化处理。
//! 详见 spec § 4.7。

use regex::Regex;
use std::sync::OnceLock;

pub struct NormalizedOutput(pub String);

impl NormalizedOutput {
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub fn into_inner(self) -> String {
        self.0
    }
    pub fn byte_len(&self) -> usize {
        self.0.len()
    }
}

pub enum NormalizationRule {
    AnsiStrip,
    ReplaceTimestamps,
    ReplaceTempPath,
    ReplaceBuildHash,
    ReplacePid,
    ReplaceUuid,
}

pub struct Normalizer {
    rules: Vec<NormalizationRule>,
}

impl Normalizer {
    pub fn builtin() -> Self {
        // 顺序敏感：UUID 必须先于 BuildHash，否则 UUID 末段 12 位 hex 会被
        // build-hash 规则吞掉（例：`a716-446655440000` 被替换为 `a716-<HASH>`）。
        Self {
            rules: vec![
                NormalizationRule::AnsiStrip,
                NormalizationRule::ReplaceTimestamps,
                NormalizationRule::ReplaceTempPath,
                NormalizationRule::ReplaceUuid,
                NormalizationRule::ReplaceBuildHash,
                NormalizationRule::ReplacePid,
            ],
        }
    }

    pub fn normalize(&self, raw: &str) -> NormalizedOutput {
        let mut out = raw.to_string();
        for rule in &self.rules {
            out = match rule {
                NormalizationRule::AnsiStrip => strip_ansi(&out),
                NormalizationRule::ReplaceTimestamps => replace_timestamps(&out),
                NormalizationRule::ReplaceTempPath => replace_temp_path(&out),
                NormalizationRule::ReplaceBuildHash => replace_build_hash(&out),
                NormalizationRule::ReplacePid => replace_pid(&out),
                NormalizationRule::ReplaceUuid => replace_uuid(&out),
            };
        }
        NormalizedOutput(out)
    }

    pub fn normalize_lossless(&self, raw: &str) -> NormalizedOutput {
        NormalizedOutput(strip_ansi(raw))
    }
}

fn ansi_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\x1b\[[0-9;?]*[a-zA-Z]").unwrap())
}
fn strip_ansi(s: &str) -> String {
    ansi_re().replace_all(s, "").to_string()
}

fn timestamp_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(
            r"(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?|\d{1,3}\.\d{1,3}s|\d{1,3}ms)",
        )
        .unwrap()
    })
}
fn replace_timestamps(s: &str) -> String {
    timestamp_re().replace_all(s, "<TS>").to_string()
}

fn temp_path_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"(/tmp/[^\s:]+|/private/var/folders/[^\s:]+|/var/folders/[^\s:]+)").unwrap()
    })
}
fn replace_temp_path(s: &str) -> String {
    temp_path_re().replace_all(s, "<TMP>").to_string()
}

fn build_hash_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"([a-zA-Z_][a-zA-Z0-9_]*)-([0-9a-f]{12,16})\b").unwrap())
}
fn replace_build_hash(s: &str) -> String {
    build_hash_re().replace_all(s, "$1-<HASH>").to_string()
}

fn pid_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"(?i)\bpid[=: ]+(\d{2,7})\b").unwrap())
}
fn replace_pid(s: &str) -> String {
    pid_re().replace_all(s, "pid=<PID>").to_string()
}

fn uuid_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r"[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}").unwrap()
    })
}
fn replace_uuid(s: &str) -> String {
    uuid_re().replace_all(s, "<UUID>").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_stripped() {
        let raw = "\x1b[31merror\x1b[0m: foo";
        let n = Normalizer::builtin();
        assert_eq!(n.normalize(raw).as_str(), "error: foo");
    }

    #[test]
    fn iso_timestamp_replaced() {
        let raw = "2026-05-11T08:30:00.123Z something happened";
        let n = Normalizer::builtin();
        assert_eq!(n.normalize(raw).as_str(), "<TS> something happened");
    }

    #[test]
    fn finished_duration_replaced() {
        let raw = "Finished in 1.23s ok";
        let n = Normalizer::builtin();
        let out = n.normalize(raw);
        assert!(out.as_str().contains("<TS>"));
        assert!(!out.as_str().contains("1.23s"));
    }

    #[test]
    fn temp_path_replaced() {
        let raw = "/tmp/cargo-xxxx/build.log /private/var/folders/abc/T/foo";
        let n = Normalizer::builtin();
        let out = n.normalize(raw);
        assert_eq!(out.as_str().matches("<TMP>").count(), 2);
    }

    #[test]
    fn build_hash_replaced() {
        let raw = "target/debug/deps/foo-abc123def456.rlib";
        let n = Normalizer::builtin();
        let out = n.normalize(raw);
        assert_eq!(out.as_str(), "target/debug/deps/foo-<HASH>.rlib");
    }

    #[test]
    fn pid_replaced() {
        let raw = "spawning child pid=12345 ok";
        let n = Normalizer::builtin();
        let out = n.normalize(raw);
        assert!(out.as_str().contains("pid=<PID>"));
        assert!(!out.as_str().contains("12345"));
    }

    #[test]
    fn uuid_replaced() {
        let raw = "req=550e8400-e29b-41d4-a716-446655440000";
        let n = Normalizer::builtin();
        let out = n.normalize(raw);
        assert_eq!(out.as_str(), "req=<UUID>");
    }

    #[test]
    fn determinism_n_times_byte_identical() {
        let raw = "\x1b[31mfoo\x1b[0m at 2026-05-11T08:30:00Z /tmp/x foo-abc123def456";
        let n = Normalizer::builtin();
        let first = n.normalize(raw).into_inner();
        for _ in 0..1000 {
            assert_eq!(n.normalize(raw).into_inner(), first);
        }
    }

    #[test]
    fn does_not_munge_normal_text() {
        let raw = "fn main() { println!(\"hello\"); }";
        let n = Normalizer::builtin();
        assert_eq!(n.normalize(raw).as_str(), raw);
    }
}

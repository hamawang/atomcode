//! PreserveExecutor — pipeline 内置，按 PreserveSpec 执行 keyword-preserve 压缩。
//! 详见 spec § 4.8.2。

use crate::ctx_pipeline::dangerous::PreserveSpec;
use crate::ctx_pipeline::policy::CompressOutcome;

pub struct PreserveExecutor;

impl PreserveExecutor {
    pub fn execute(input: &str, spec: &PreserveSpec) -> CompressOutcome {
        let lines: Vec<&str> = input.lines().collect();
        let total = lines.len();

        // 找出包含 keyword 的行索引
        let mut keep_idx: Vec<bool> = vec![false; total];
        for (i, line) in lines.iter().enumerate() {
            for kw in spec.keywords {
                if line.contains(kw) {
                    keep_idx[i] = true;
                    break;
                }
            }
        }

        if !keep_idx.iter().any(|matched| *matched) {
            return CompressOutcome::FallbackRaw("preserve-no-match");
        }

        // 扩展前后 context_lines
        let mut expanded: Vec<bool> = vec![false; total];
        for (i, &is_match) in keep_idx.iter().enumerate() {
            if is_match {
                let lo = i.saturating_sub(spec.context_lines);
                let hi = (i + spec.context_lines + 1).min(total);
                for j in lo..hi {
                    expanded[j] = true;
                }
            }
        }

        // 合并 + 中间断层用 marker 替代
        let mut out = String::new();
        let mut dropped = 0usize;
        let mut i = 0;
        while i < total {
            if expanded[i] {
                out.push_str(lines[i]);
                out.push('\n');
                i += 1;
            } else {
                let start = i;
                while i < total && !expanded[i] {
                    i += 1;
                }
                let gap = i - start;
                dropped += gap;
                if gap > 0 {
                    out.push_str(&format!(
                        "<atomcode-ctx dropped=\"{}\" reason=\"between-preserve\"/>\n",
                        gap
                    ));
                }
            }
        }

        if dropped == 0 {
            CompressOutcome::Skipped
        } else {
            CompressOutcome::Compressed {
                text: out,
                dropped_lines: dropped,
                reason: "preserve-lines",
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserve_keeps_matching_lines_plus_context() {
        let input =
            "line1\nline2\nFAILED line3\nline4\nline5\nline6\nFAILED line7\nline8\nline9\nline10";
        let spec = PreserveSpec {
            keywords: &["FAILED"],
            context_lines: 1,
        };
        match PreserveExecutor::execute(input, &spec) {
            CompressOutcome::Compressed {
                text,
                dropped_lines,
                ..
            } => {
                assert!(text.contains("FAILED line3"));
                assert!(text.contains("FAILED line7"));
                assert!(text.contains("line2")); // context
                assert!(text.contains("line4")); // context
                assert!(!text.contains("line10")); // dropped
                assert!(text.contains("<atomcode-ctx dropped="));
                assert_eq!(dropped_lines, 4); // line1, line9, line10 (and 1 more)
            }
            _ => panic!("expected Compressed"),
        }
    }

    #[test]
    fn preserve_skipped_when_all_kept() {
        let input = "FAILED a\nFAILED b\nFAILED c";
        let spec = PreserveSpec {
            keywords: &["FAILED"],
            context_lines: 5,
        };
        assert!(matches!(
            PreserveExecutor::execute(input, &spec),
            CompressOutcome::Skipped
        ));
    }

    #[test]
    fn preserve_falls_back_when_no_match() {
        let input = "line1\nline2\nline3";
        let spec = PreserveSpec {
            keywords: &["FAILED"],
            context_lines: 0,
        };
        assert!(matches!(
            PreserveExecutor::execute(input, &spec),
            CompressOutcome::FallbackRaw("preserve-no-match")
        ));
    }
}

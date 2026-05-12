//! Marker helpers for pipeline-managed tool output.
//!
//! Markers are intentionally plain text so both the model and humans can see
//! when output is complete or partial. The parser only needs to understand
//! markers emitted by this crate.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Completeness {
    CompleteRaw,
    CompleteNormalized,
    PartialWithRecovery,
    SummaryOnly,
}

impl Completeness {
    pub fn as_str(self) -> &'static str {
        match self {
            Completeness::CompleteRaw => "complete-raw",
            Completeness::CompleteNormalized => "complete-normalized",
            Completeness::PartialWithRecovery => "partial",
            Completeness::SummaryOnly => "summary-only",
        }
    }

    fn from_str(value: &str) -> Option<Self> {
        match value {
            "complete-raw" => Some(Completeness::CompleteRaw),
            "complete-normalized" => Some(Completeness::CompleteNormalized),
            "partial" => Some(Completeness::PartialWithRecovery),
            "summary-only" => Some(Completeness::SummaryOnly),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineMarker {
    pub completeness: Completeness,
    pub raw_ref: String,
    pub dropped_lines: usize,
    pub reason: String,
}

pub fn format_complete_raw_marker(raw_ref: &str, reason: &str) -> String {
    format_marker(&PipelineMarker {
        completeness: Completeness::CompleteRaw,
        raw_ref: raw_ref.to_string(),
        dropped_lines: 0,
        reason: reason.to_string(),
    })
}

pub fn format_partial_marker(raw_ref: &str, dropped_lines: usize, reason: &str) -> String {
    format_marker(&PipelineMarker {
        completeness: Completeness::PartialWithRecovery,
        raw_ref: raw_ref.to_string(),
        dropped_lines,
        reason: reason.to_string(),
    })
}

pub fn format_marker(marker: &PipelineMarker) -> String {
    format!(
        "\n<atomcode-ctx completeness=\"{}\" dropped_lines=\"{}\" reason=\"{}\" raw_ref=\"{}\" recovery_tool=\"read_tool_output\"/>\n",
        marker.completeness.as_str(),
        marker.dropped_lines,
        escape_attr(&marker.reason),
        marker.raw_ref,
    )
}

pub fn extract_marker(text: &str) -> Option<PipelineMarker> {
    let start = text.rfind("<atomcode-ctx ")?;
    let rest = &text[start..];
    let end = rest.find("/>")?;
    parse_marker(&rest[..end + 2])
}

pub fn extract_terminal_marker(text: &str) -> Option<PipelineMarker> {
    let start = text.rfind("<atomcode-ctx ")?;
    let rest = &text[start..];
    let end = rest.find("/>")? + 2;
    if !rest[end..].trim().is_empty() {
        return None;
    }
    parse_marker(&rest[..end])
}

pub fn has_pipeline_marker(text: &str) -> bool {
    extract_marker(text).is_some()
}

pub fn has_terminal_pipeline_marker(text: &str) -> bool {
    extract_terminal_marker(text).is_some()
}

fn parse_marker(marker: &str) -> Option<PipelineMarker> {
    let raw_ref = attr(marker, "raw_ref")?;
    if !is_valid_raw_ref(raw_ref) {
        return None;
    }

    Some(PipelineMarker {
        completeness: Completeness::from_str(attr(marker, "completeness")?)?,
        raw_ref: raw_ref.to_string(),
        dropped_lines: attr(marker, "dropped_lines")
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0),
        reason: attr(marker, "reason").unwrap_or("").to_string(),
    })
}

fn attr<'a>(marker: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("{key}=\"");
    let start = marker.find(&needle)? + needle.len();
    let tail = &marker[start..];
    let end = tail.find('"')?;
    Some(&tail[..end])
}

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('"', "&quot;")
}

fn is_valid_raw_ref(raw_ref: &str) -> bool {
    let Some(hex) = raw_ref.strip_prefix("sha256:") else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marker_round_trips_partial() {
        let raw_ref = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let text = format!(
            "hello{}",
            format_partial_marker(raw_ref, 42, "tail-truncate")
        );
        let marker = extract_marker(&text).expect("marker present");
        assert_eq!(marker.completeness, Completeness::PartialWithRecovery);
        assert_eq!(marker.raw_ref, raw_ref);
        assert_eq!(marker.dropped_lines, 42);
        assert_eq!(marker.reason, "tail-truncate");
    }

    #[test]
    fn terminal_marker_requires_marker_at_end() {
        let raw_ref = "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let text = format!("hello{}trailing", format_partial_marker(raw_ref, 1, "tail"));

        assert!(extract_marker(&text).is_some());
        assert!(extract_terminal_marker(&text).is_none());
    }

    #[test]
    fn marker_rejects_invalid_raw_ref() {
        let text = format!(
            "hello{}",
            "\n<atomcode-ctx completeness=\"partial\" dropped_lines=\"1\" reason=\"tail\" raw_ref=\"sha256:abcd\" recovery_tool=\"read_tool_output\"/>\n"
        );

        assert!(extract_marker(&text).is_none());
    }
}

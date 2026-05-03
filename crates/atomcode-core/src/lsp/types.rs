use serde::{Deserialize, Serialize};

// Like Java: @Data class Position { int line; int character; } — 0-based LSP coordinate
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub line: u32,
    pub character: u32,
}

// Like Java: @Data class Range { Position start; Position end; } — LSP text range
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

// Like Java: @Data class Location { String uri; Range range; } — LSP file location reference
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Location {
    pub uri: String,
    pub range: Range,
}

// Like Java: enum with int discriminants — maps LSP diagnostic severity codes (1-4) to named variants
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagnosticSeverity {
    Error = 1,
    Warning = 2,
    Info = 3,
    Hint = 4,
}

// Like Java: enum methods — convert from raw LSP int and get human-readable label
impl DiagnosticSeverity {
    pub fn from_lsp(value: u32) -> Self {
        // Like Java: switch on int value — exhaustive mapping of LSP severity codes (default = Hint)
        match value {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Info,
            _ => Self::Hint,
        }
    }

    // Like Java: returns String — &'static str is a compile-time constant string literal, zero allocation
    pub fn label(&self) -> &'static str {
        // Like Java: switch on enum — exhaustive match ensures all four variants are handled
        match self {
            Self::Error => "ERROR",
            Self::Warning => "WARN",
            Self::Info => "INFO",
            Self::Hint => "HINT",
        }
    }
}

// Like Java: @Data class Diagnostic — LSP diagnostic message with file path, position, severity, source
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub file: String,
    pub line: u32,
    pub column: u32,
    // Like Java: Optional<Integer> — end position is optional (single-line diagnostics omit it)
    pub end_line: Option<u32>,
    pub end_column: Option<u32>,
    pub severity: DiagnosticSeverity,
    pub message: String,
    // Like Java: Optional<String> — diagnostic source name (e.g. "rust-analyzer"), may be absent
    pub source: Option<String>,
    // Like Java: Optional<String> — error/warning code (e.g. "E0001"), may be absent
    pub code: Option<String>,
}

// Like Java: instance method — format diagnostic fields into a human-readable display line like IDE output
impl Diagnostic {
    // Like Java: returns String — format!("...", args) is like String.format("...", args)
    pub fn display_line(&self) -> String {
        let sev = self.severity.label();
        // Like Java: code.map(c -> " " + c).orElse("") — Optional<String> transformation with default
        let code = self
            .code
            .as_deref()
            .map(|c| format!(" {}", c))
            .unwrap_or_default();
        let src = self
            .source
            .as_deref()
            .map(|s| format!(" ({})", s))
            .unwrap_or_default();
        format!(
            "{}:{}:{} [{}]{} {}{}",
            self.file, self.line, self.column, sev, code, self.message, src
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_display_line() {
        let diag = Diagnostic {
            file: "src/main.rs".into(),
            line: 10,
            column: 5,
            end_line: Some(10),
            end_column: Some(15),
            severity: DiagnosticSeverity::Error,
            message: "unused variable".into(),
            source: Some("rust-analyzer".into()),
            code: Some("E0001".into()),
        };
        assert_eq!(
            diag.display_line(),
            "src/main.rs:10:5 [ERROR] E0001 unused variable (rust-analyzer)"
        );

        // Without code and source
        let diag2 = Diagnostic {
            file: "lib.rs".into(),
            line: 1,
            column: 1,
            end_line: None,
            end_column: None,
            severity: DiagnosticSeverity::Warning,
            message: "deprecated function".into(),
            source: None,
            code: None,
        };
        assert_eq!(
            diag2.display_line(),
            "lib.rs:1:1 [WARN] deprecated function"
        );
    }

    #[test]
    fn severity_ordering() {
        assert!(DiagnosticSeverity::Error < DiagnosticSeverity::Warning);
        assert!(DiagnosticSeverity::Warning < DiagnosticSeverity::Info);
        assert!(DiagnosticSeverity::Info < DiagnosticSeverity::Hint);
    }

    #[test]
    fn severity_from_lsp() {
        assert_eq!(DiagnosticSeverity::from_lsp(1), DiagnosticSeverity::Error);
        assert_eq!(DiagnosticSeverity::from_lsp(2), DiagnosticSeverity::Warning);
        assert_eq!(DiagnosticSeverity::from_lsp(3), DiagnosticSeverity::Info);
        assert_eq!(DiagnosticSeverity::from_lsp(4), DiagnosticSeverity::Hint);
        // Unknown values default to Hint
        assert_eq!(DiagnosticSeverity::from_lsp(99), DiagnosticSeverity::Hint);
    }
}

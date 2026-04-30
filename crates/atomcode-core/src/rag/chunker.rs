//! Semantic code chunking using tree-sitter AST analysis.

use anyhow::Result;
use std::path::Path;

/// A chunk of code with metadata.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Chunk {
    /// Unique ID: blake3(file_path + line_range).
    pub id: String,
    /// Source file path.
    pub file_path: std::path::PathBuf,
    /// Symbol name (function/class/method) if extracted.
    pub symbol_name: Option<String>,
    /// Programming language.
    pub language: String,
    /// Start line (1-based).
    pub line_start: u32,
    /// End line (1-based, inclusive).
    pub line_end: u32,
    /// Raw code text.
    pub content: String,
    /// Embedding vector (filled later).
    #[serde(default)]
    pub embedding: Vec<f32>,
    /// Approximate token count.
    pub token_count: usize,
    /// File mtime when chunked.
    pub last_modified: u64,
}

/// Detect language from file extension.
fn detect_language(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?;
    match ext {
        "rs" => Some("rust"),
        "py" => Some("python"),
        "js" | "mjs" | "cjs" => Some("javascript"),
        "ts" | "mts" | "cts" => Some("typescript"),
        "go" => Some("go"),
        "java" => Some("java"),
        "c" | "h" => Some("c"),
        "cpp" | "cc" | "cxx" | "hpp" => Some("cpp"),
        "cs" => Some("c_sharp"),
        "html" | "htm" => Some("html"),
        _ => None,
    }
}

/// Get tree-sitter Language for a language name.
fn ts_language(lang: &str) -> Option<tree_sitter::Language> {
    match lang {
        "rust" => Some(tree_sitter_rust::LANGUAGE.into()),
        "python" => Some(tree_sitter_python::LANGUAGE.into()),
        "javascript" => Some(tree_sitter_javascript::LANGUAGE.into()),
        "typescript" => Some(tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()),
        "go" => Some(tree_sitter_go::LANGUAGE.into()),
        "java" => Some(tree_sitter_java::LANGUAGE.into()),
        "c" => Some(tree_sitter_c::LANGUAGE.into()),
        "cpp" => Some(tree_sitter_cpp::LANGUAGE.into()),
        "c_sharp" => Some(tree_sitter_c_sharp::LANGUAGE.into()),
        "html" => Some(tree_sitter_html::LANGUAGE.into()),
        _ => None,
    }
}

/// Approximate token count (4 chars ≈ 1 token).
fn approx_tokens(text: &str) -> usize {
    (text.len() + 3) / 4
}

/// Chunk a file using tree-sitter AST analysis.
pub fn chunk_file(
    file_path: &Path,
    content: &str,
    chunk_size: usize,
    chunk_overlap: usize,
) -> Result<Vec<Chunk>> {
    let language = detect_language(file_path).unwrap_or("text");
    let mtime = file_path
        .metadata()
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let lines: Vec<&str> = content.lines().collect();

    // Try tree-sitter chunking
    if let Some(ts_lang) = ts_language(language) {
        let chunks =
            chunk_with_treesitter(file_path, &lines, language, ts_lang, chunk_size, mtime)?;
        if !chunks.is_empty() {
            return Ok(chunks);
        }
    }

    // Fallback: sliding window
    Ok(chunk_sliding_window(
        file_path,
        &lines,
        language,
        chunk_size,
        chunk_overlap,
        mtime,
    ))
}

/// Tree-sitter based chunking.
fn chunk_with_treesitter(
    file_path: &Path,
    lines: &[&str],
    language: &str,
    ts_lang: tree_sitter::Language,
    chunk_size: usize,
    mtime: u64,
) -> Result<Vec<Chunk>> {
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&ts_lang)?;
    let content = lines.join("\n");
    let source_bytes = content.as_bytes();
    let tree = parser
        .parse(&content, None)
        .ok_or_else(|| anyhow::anyhow!("tree-sitter parse failed"))?;

    let root = tree.root_node();
    let mut chunks = Vec::new();
    let mut grouped_items: Vec<(u32, u32, String)> = Vec::new();

    for child in root.children(&mut root.walk()) {
        let start_line = child.start_position().row as u32 + 1;
        let end_line = child.end_position().row as u32 + 1;

        let symbol_name = extract_symbol_name(&child, source_bytes, language);

        let chunk_lines: String = lines[((start_line - 1) as usize)..(end_line as usize)]
            .iter()
            .copied()
            .collect::<Vec<_>>()
            .join("\n");

        if symbol_name.is_some() {
            // Flush grouped items first
            if !grouped_items.is_empty() {
                let grouped_text = grouped_items
                    .iter()
                    .map(|(_, _, t)| t.as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                if approx_tokens(&grouped_text) > 20 {
                    let g_start = grouped_items.first().unwrap().0;
                    let g_end = grouped_items.last().unwrap().1;
                    chunks.push(make_chunk(
                        file_path,
                        g_start,
                        g_end,
                        &grouped_text,
                        None,
                        language,
                        mtime,
                    ));
                }
                grouped_items.clear();
            }

            if approx_tokens(&chunk_lines) <= chunk_size {
                chunks.push(make_chunk(
                    file_path,
                    start_line,
                    end_line,
                    &chunk_lines,
                    symbol_name,
                    language,
                    mtime,
                ));
            } else {
                let sub_chunks = chunk_sliding_window(
                    file_path,
                    &lines[((start_line - 1) as usize)..(end_line as usize)],
                    language,
                    chunk_size,
                    64,
                    mtime,
                );
                chunks.extend(sub_chunks);
            }
        } else {
            grouped_items.push((start_line, end_line, chunk_lines));
        }
    }

    // Flush remaining grouped items
    if !grouped_items.is_empty() {
        let grouped_text = grouped_items
            .iter()
            .map(|(_, _, t)| t.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        if approx_tokens(&grouped_text) > 20 {
            let g_start = grouped_items.first().unwrap().0;
            let g_end = grouped_items.last().unwrap().1;
            chunks.push(make_chunk(
                file_path,
                g_start,
                g_end,
                &grouped_text,
                None,
                language,
                mtime,
            ));
        }
    }

    Ok(chunks)
}

/// Extract symbol name from a tree-sitter node.
fn extract_symbol_name<'a>(
    node: &tree_sitter::Node<'a>,
    source: &'a [u8],
    language: &str,
) -> Option<String> {
    let kind = node.kind();
    let is_symbol = match language {
        "rust" => matches!(
            kind,
            "function_item" | "impl_item" | "struct_item" | "enum_item" | "trait_item"
        ),
        "python" => matches!(kind, "function_definition" | "class_definition"),
        "javascript" | "typescript" => matches!(
            kind,
            "function_declaration"
                | "class_declaration"
                | "method_definition"
                | "arrow_function"
                | "lexical_declaration"
        ),
        "go" => matches!(
            kind,
            "function_declaration" | "method_declaration" | "type_declaration"
        ),
        "java" => matches!(
            kind,
            "method_declaration" | "class_declaration" | "interface_declaration"
        ),
        "c" | "cpp" => matches!(
            kind,
            "function_definition" | "struct_specifier" | "class_specifier"
        ),
        "c_sharp" => matches!(
            kind,
            "method_declaration" | "class_declaration" | "interface_declaration"
        ),
        _ => false,
    };

    if !is_symbol {
        return None;
    }

    for child in node.children(&mut node.walk()) {
        match child.kind() {
            "identifier" | "type_identifier" | "field_identifier" | "property_identifier" => {
                return child
                    .utf8_text(source)
                    .ok()
                    .map(|s| s.to_string());
            }
            _ => {}
        }
    }

    if kind == "impl_item" || kind == "impl" {
        for child in node.children(&mut node.walk()) {
            if child.kind() == "type_identifier" {
                return child
                    .utf8_text(source)
                    .ok()
                    .map(|s| format!("impl {}", s));
            }
        }
    }

    None
}

/// Sliding window chunking — fallback for unsupported languages.
fn chunk_sliding_window(
    file_path: &Path,
    lines: &[&str],
    language: &str,
    chunk_size: usize,
    chunk_overlap: usize,
    mtime: u64,
) -> Vec<Chunk> {
    let mut chunks = Vec::new();
    let max_chars = chunk_size * 4;
    let overlap_chars = chunk_overlap * 4;

    let mut start = 0;
    while start < lines.len() {
        let mut end = start;
        let mut char_count = 0;

        while end < lines.len() {
            char_count += lines[end].len() + 1;
            if char_count > max_chars && end > start {
                break;
            }
            end += 1;
        }

        let chunk_text: String = lines[start..end]
            .iter()
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        chunks.push(make_chunk(
            file_path,
            (start + 1) as u32,
            end as u32,
            &chunk_text,
            None,
            language,
            mtime,
        ));

        let advance_chars = char_count.saturating_sub(overlap_chars);
        let advance_lines = if advance_chars > 0 {
            let mut acc = 0;
            let mut n = 0;
            for i in start..end {
                acc += lines[i].len() + 1;
                n += 1;
                if acc >= advance_chars {
                    break;
                }
            }
            n.max(1)
        } else {
            1
        };
        start += advance_lines;
    }

    chunks
}

fn make_chunk(
    file_path: &Path,
    line_start: u32,
    line_end: u32,
    content: &str,
    symbol_name: Option<String>,
    language: &str,
    mtime: u64,
) -> Chunk {
    let id_input = format!("{}:{}-{}", file_path.display(), line_start, line_end);
    let id = blake3::hash(id_input.as_bytes()).to_hex().to_string();

    Chunk {
        id,
        file_path: file_path.to_path_buf(),
        symbol_name,
        language: language.to_string(),
        line_start,
        line_end,
        content: content.to_string(),
        embedding: Vec::new(),
        token_count: approx_tokens(content),
        last_modified: mtime,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detect_language_rust() {
        assert_eq!(detect_language(Path::new("main.rs")), Some("rust"));
        assert_eq!(detect_language(Path::new("app.py")), Some("python"));
        assert_eq!(detect_language(Path::new("foo.xyz")), None);
    }

    #[test]
    fn approx_tokens_basic() {
        assert_eq!(approx_tokens("hello"), 2);
        assert_eq!(approx_tokens("a"), 1);
        assert_eq!(approx_tokens("12345678"), 2);
    }

    #[test]
    fn chunk_sliding_window_basic() {
        let lines: Vec<&str> = (0..100).map(|_| "let x = 1;").collect();
        let path = PathBuf::from("test.rs");
        let chunks = chunk_sliding_window(&path, &lines, "rust", 50, 10, 0);
        assert!(chunks.len() > 1);
        for chunk in &chunks {
            assert!(chunk.line_start >= 1);
            assert!(chunk.line_end >= chunk.line_start);
            assert!(!chunk.content.is_empty());
        }
    }

    #[test]
    fn chunk_rust_function() {
        let code = r#"use std::io;

fn hello() {
    println!("hello");
}

fn world() {
    println!("world");
}
"#;
        let path = PathBuf::from("test.rs");
        let chunks = chunk_file(&path, code, 512, 64).unwrap();
        assert!(chunks.len() >= 2);
        let names: Vec<Option<&str>> = chunks.iter().map(|c| c.symbol_name.as_deref()).collect();
        assert!(names.contains(&Some("hello")));
        assert!(names.contains(&Some("world")));
    }

    #[test]
    fn chunk_python_function() {
        let code = r#"import os

def greet(name):
    return f"Hello, {name}"

class Foo:
    def bar(self):
        pass
"#;
        let path = PathBuf::from("test.py");
        let chunks = chunk_file(&path, code, 512, 64).unwrap();
        assert!(chunks.len() >= 2);
    }

    #[test]
    fn chunk_id_is_deterministic() {
        let path = PathBuf::from("test.rs");
        let c1 = make_chunk(&path, 1, 10, "content", None, "rust", 0);
        let c2 = make_chunk(&path, 1, 10, "content", None, "rust", 0);
        assert_eq!(c1.id, c2.id);
    }
}

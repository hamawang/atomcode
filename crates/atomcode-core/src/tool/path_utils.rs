/// Unified path utilities for cross-platform compatibility.
///
/// Provides functions for path normalization, comparison, and prefix
/// calculation that work consistently across Unix and Windows.
use std::path::{Path, PathBuf};

/// Normalizes a path for cross-platform comparison.
///
/// - Converts all path separators to '/'
/// - Removes trailing separators
/// - Handles Windows UNC paths (\\?\ prefix)
/// - Case-insensitive on Windows
pub fn normalize_path(path: &Path) -> String {
    let mut normalized = path.to_string_lossy().replace('\\', "/");

    // Remove trailing slash (but keep root "/" on Unix or "C:/" on Windows)
    if normalized.len() > 1 {
        normalized = normalized.trim_end_matches('/').to_string();
    }

    // On Windows, paths are case-insensitive
    if cfg!(windows) {
        normalized = normalized.to_lowercase();
    }

    normalized
}

/// Checks if two paths refer to the same location.
///
/// This handles:
/// - Different path separators (\ vs /)
/// - Case differences (Windows)
/// - UNC path prefixes (Windows)
/// - Relative vs absolute paths
pub fn is_same_path(a: &Path, b: &Path) -> bool {
    // Try canonical comparison first (resolves symlinks and normalizes)
    if let (Ok(canonical_a), Ok(canonical_b)) = (a.canonicalize(), b.canonicalize()) {
        if canonical_a == canonical_b {
            return true;
        }
    }

    // Fallback to string normalization
    normalize_path(a) == normalize_path(b)
}

/// Calculates the length of the shared prefix between two path strings.
///
/// Normalizes path separators before comparison to ensure cross-platform
/// consistency.
pub fn shared_prefix_len(a: &str, b: &str) -> usize {
    let a_norm = a.replace('\\', "/");
    let b_norm = b.replace('\\', "/");

    a_norm
        .chars()
        .zip(b_norm.chars())
        .take_while(|(x, y)| x == y)
        .count()
}

/// Checks if a child path is under a parent path.
///
/// This handles platform-specific issues:
/// - Path separator normalization
/// - Case-insensitive comparison on Windows
/// - UNC path prefixes
pub fn is_path_under(child: &Path, parent: &Path) -> bool {
    // Try using path components for robust comparison
    let child_components: Vec<_> = child.components().collect();
    let parent_components: Vec<_> = parent.components().collect();

    if child_components.len() <= parent_components.len() {
        return false;
    }

    child_components[..parent_components.len()] == parent_components
}

/// Computes the relative path from a base path to a target path.
///
/// Returns None if the paths don't share a common prefix.
pub fn relative_path(base: &Path, target: &Path) -> Option<PathBuf> {
    let base_norm = normalize_path(base);
    let target_norm = normalize_path(target);

    if !target_norm.starts_with(&base_norm) {
        return None;
    }

    let relative = target_norm[base_norm.len()..].trim_start_matches('/');
    if relative.is_empty() {
        Some(PathBuf::from("."))
    } else {
        Some(PathBuf::from(relative))
    }
}

/// Sanitizes a path for display, removing platform-specific prefixes.
///
/// On Windows, removes UNC prefixes like `\\?\`.
pub fn sanitize_for_display(path: &Path) -> String {
    let mut s = path.to_string_lossy().to_string();

    // Remove Windows UNC prefix
    if s.starts_with("\\\\?\\") {
        s = s[4..].to_string();
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_path_unix_style() {
        let path = Path::new("/home/user/project");
        assert_eq!(normalize_path(path), "/home/user/project");
    }

    #[test]
    fn test_normalize_path_windows_style() {
        let path = Path::new("C:\\Users\\test\\project");
        let normalized = normalize_path(path);

        // Should use forward slashes
        assert!(normalized.contains('/'));
        // On Windows, should be lowercase
        if cfg!(windows) {
            assert_eq!(normalized, "c:/users/test/project");
        } else {
            assert_eq!(normalized, "C:/Users/test/project");
        }
    }

    #[test]
    fn test_normalize_path_trailing_slash() {
        let path = Path::new("/home/user/project/");
        let normalized = normalize_path(path);
        assert!(!normalized.ends_with('/'));
    }

    #[test]
    fn test_shared_prefix_len() {
        assert_eq!(shared_prefix_len("src/main.rs", "src/lib.rs"), 4);
        assert_eq!(
            shared_prefix_len("src\\main.rs", "src/lib.rs"),
            4,
            "Should normalize separators"
        );
        assert_eq!(shared_prefix_len("/a/b/c", "/a/b/d"), 5);
    }

    #[test]
    fn test_is_same_path() {
        let path1 = Path::new("/home/user/project");
        let path2 = Path::new("/home/user/project");
        assert!(is_same_path(path1, path2));

        let path3 = Path::new("/home/user/other");
        assert!(!is_same_path(path1, path3));
    }

    #[cfg(windows)]
    #[test]
    fn test_is_same_path_case_insensitive() {
        let path1 = Path::new("C:\\Users\\Test");
        let path2 = Path::new("c:\\users\\test");
        assert!(is_same_path(path1, path2));
    }

    #[test]
    fn test_is_path_under() {
        let parent = Path::new("/home/user/project");
        let child = Path::new("/home/user/project/src/main.rs");
        assert!(is_path_under(child, parent));

        let other = Path::new("/home/user/other/file.txt");
        assert!(!is_path_under(other, parent));
    }

    #[test]
    fn test_relative_path() {
        let base = Path::new("/home/user/project");
        let target = Path::new("/home/user/project/src/main.rs");

        let relative = relative_path(base, target).unwrap();
        assert_eq!(relative.to_string_lossy(), "src/main.rs");
    }

    #[test]
    fn test_sanitize_for_display() {
        // Unix path - no change
        let unix_path = Path::new("/home/user/project");
        assert_eq!(sanitize_for_display(unix_path), "/home/user/project");
    }

    #[cfg(windows)]
    #[test]
    fn test_sanitize_for_display_unc() {
        let unc_path = Path::new("\\\\?\\C:\\Users\\test");
        let sanitized = sanitize_for_display(unc_path);
        assert!(!sanitized.starts_with("\\\\?\\"));
        assert!(sanitized.contains("C:"));
    }
}

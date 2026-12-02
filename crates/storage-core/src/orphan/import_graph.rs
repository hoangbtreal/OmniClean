//! Detector D: TypeScript/JavaScript static import graph analysis.
//!
//! Parses relative imports/requires, builds dependency graph, and flags files that are unreachable
//! from project entry points. Respects case-sensitivity (critical for WSL2/Linux).

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::platform::paths_equal;
use super::{OrphanConfidence, OrphanDetector, OrphanFile, ScanPlatform};

/// Supported source file extensions for import graph analysis.
const CODE_EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "cjs"];

/// Recognised common entry point filenames.
const ENTRY_FILE_STEMS: &[&str] = &[
    "index",
    "main",
    "app",
    "server",
    "vite.config",
    "next.config",
    "tailwind.config",
    "webpack.config",
    "setupTests",
    "vitest.config",
    "jest.config",
];

/// Extracts relative import targets from JavaScript / TypeScript source code.
///
/// Matches:
/// - `from './foo'` or `from "../foo"`
/// - `require('./foo')`
/// - `import('./foo')`
#[must_use]
pub fn extract_relative_imports(content: &str) -> Vec<String> {
    let mut targets = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        // Skip comment lines
        if trimmed.starts_with("//") || trimmed.starts_with("/*") || trimmed.starts_with('*') {
            continue;
        }

        // Look for occurrences of `'` or `"`
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'\'' || bytes[i] == b'"' || bytes[i] == b'`' {
                let quote = bytes[i];
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end] != quote {
                    end += 1;
                }
                if end < bytes.len() {
                    let literal = &line[start..end];
                    // Only process relative imports starting with ./ or ../
                    if literal.starts_with("./") || literal.starts_with("../") {
                        // Check if preceded by import/from/require
                        let prefix = &line[..i];
                        if prefix.contains("import")
                            || prefix.contains("from")
                            || prefix.contains("require")
                        {
                            targets.push(literal.to_string());
                        }
                    }
                    i = end + 1;
                    continue;
                }
            }
            i += 1;
        }
    }

    targets
}

/// Resolves an import string relative to the importing file's directory.
#[must_use]
pub fn resolve_import(
    importer_path: &Path,
    import_str: &str,
    all_known_files: &HashSet<String>,
    case_sensitive: bool,
) -> Option<String> {
    let parent = importer_path.parent()?;
    let direct_candidate = parent.join(import_str);

    // Candidates: direct, plus code extensions, plus index with code extensions
    let mut candidates = Vec::new();
    candidates.push(direct_candidate.clone());

    for ext in CODE_EXTENSIONS {
        candidates.push(parent.join(format!("{}.{}", import_str, ext)));
        candidates.push(parent.join(format!("{}/index.{}", import_str, ext)));
    }

    for c in candidates {
        let c_str = c.to_string_lossy();
        if let Some(matched) = all_known_files
            .iter()
            .find(|known| paths_equal(known, &c_str, case_sensitive))
        {
            return Some(matched.clone());
        }
    }

    None
}

/// Determines whether a file is naturally an entry point (e.g. `main.ts`, `App.tsx`, test file).
#[must_use]
pub fn is_natural_entry_point(path: &Path) -> bool {
    let file_name = match path.file_name().and_then(|n| n.to_str()) {
        Some(n) => n,
        None => return false,
    };

    let stem = match path.file_stem().and_then(|s| s.to_str()) {
        Some(s) => s,
        None => return false,
    };

    let lower_stem = stem.to_lowercase();
    let lower_name = file_name.to_lowercase();

    // 1. Common entry point stems
    for entry in ENTRY_FILE_STEMS {
        if lower_stem == *entry {
            return true;
        }
    }

    // 2. Test files: *.test.ts, *.spec.tsx, etc.
    if lower_name.contains(".test.") || lower_name.contains(".spec.") {
        return true;
    }

    // 3. Next.js / Remix / SvelteKit special directories
    let path_str = path.to_string_lossy().replace('\\', "/").to_lowercase();
    if path_str.contains("/pages/") || path_str.contains("/app/") || path_str.contains("/routes/") {
        return true;
    }

    false
}

/// Analyzes all TS/JS files in a project directory and returns unreachable orphan candidates.
#[must_use]
pub fn analyze_import_graph(
    _project_root: &Path,
    all_source_files: &[PathBuf],
    platform: &ScanPlatform,
) -> Vec<OrphanFile> {
    let case_sensitive = platform.is_case_sensitive();

    // Map of normalized path -> PathBuf
    let mut known_file_set = HashSet::new();
    for f in all_source_files {
        known_file_set.insert(f.to_string_lossy().to_string());
    }

    // Graph: file -> set of files it imports
    let mut imports_graph: HashMap<String, Vec<String>> = HashMap::new();
    let mut imported_by_count: HashMap<String, usize> = HashMap::new();
    for f in all_source_files {
        let f_str = f.to_string_lossy().to_string();
        imported_by_count.insert(f_str, 0);
    }

    // Parse each file
    for file_path in all_source_files {
        let f_str = file_path.to_string_lossy().to_string();
        let content = match fs::read_to_string(file_path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let import_literals = extract_relative_imports(&content);
        let mut resolved_list = Vec::new();

        for imp in import_literals {
            if let Some(target) = resolve_import(file_path, &imp, &known_file_set, case_sensitive) {
                if let Some(count) = imported_by_count.get_mut(&target) {
                    *count += 1;
                }
                resolved_list.push(target);
            }
        }

        imports_graph.insert(f_str, resolved_list);
    }

    // Find all entry points and run BFS/DFS to mark reachable files
    let mut reachable = HashSet::new();
    let mut queue = Vec::new();

    for file_path in all_source_files {
        let f_str = file_path.to_string_lossy().to_string();
        if is_natural_entry_point(file_path) {
            reachable.insert(f_str.clone());
            queue.push(f_str);
        }
    }

    // BFS
    while let Some(current) = queue.pop() {
        if let Some(dependencies) = imports_graph.get(&current) {
            for dep in dependencies {
                if reachable.insert(dep.clone()) {
                    queue.push(dep.clone());
                }
            }
        }
    }

    // Candidates are files NOT reachable from any entry point AND not imported by anything
    let mut orphans = Vec::new();

    for file_path in all_source_files {
        let f_str = file_path.to_string_lossy().to_string();

        if !reachable.contains(&f_str) {
            let incoming = imported_by_count.get(&f_str).copied().unwrap_or(0);
            if incoming == 0 {
                let meta = file_path.metadata().ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let modified = meta
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);

                let display_path = super::platform::normalize_display_path(&f_str);

                orphans.push(OrphanFile {
                    path: f_str,
                    display_path,
                    size,
                    modified_at: modified,
                    detector: OrphanDetector::ImportGraph,
                    confidence: OrphanConfidence::Medium,
                    reason: "Tệp không được nạp (import) từ bất kỳ điểm đầu vào (entry point) nào"
                        .to_string(),
                    related_file: None,
                    git_tracked: false,
                    platform: platform.clone(),
                });
            }
        }
    }

    orphans
}

#[cfg(test)]
#[allow(clippy::disallowed_methods)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_relative_imports() {
        let code = r#"
            import React from 'react';
            import { Button } from './components/Button';
            import utils from "../common/utils";
            const helper = require('./helper');
            // import { Old } from './ignored/Old';
        "#;

        let imports = extract_relative_imports(code);
        assert_eq!(
            imports,
            vec![
                "./components/Button".to_string(),
                "../common/utils".to_string(),
                "./helper".to_string(),
            ]
        );
    }

    #[test]
    fn test_is_natural_entry_point() {
        assert!(is_natural_entry_point(Path::new("src/main.tsx")));
        assert!(is_natural_entry_point(Path::new("src/App.tsx")));
        assert!(is_natural_entry_point(Path::new("src/index.ts")));
        assert!(is_natural_entry_point(Path::new("src/Button.test.tsx")));
        assert!(!is_natural_entry_point(Path::new(
            "src/components/DeadComponent.tsx"
        )));
    }
}

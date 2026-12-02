//! S06 DevClean Rule Definitions & Recognition Table (§5)

use super::DevConfidence;

#[derive(Debug, Clone)]
pub struct RuleDefinition {
    pub ecosystem: &'static str,
    pub marker_files: &'static [&'static str],
    pub target_dirs: &'static [&'static str],
    pub default_confidence: DevConfidence,
    pub restore_cmd: &'static str,
    pub requires_gitignore: bool,
    pub requires_pyvenv_cfg: bool,
}

pub static ECOSYSTEM_RULES: &[RuleDefinition] = &[
    // 1. Node.js dependencies
    RuleDefinition {
        ecosystem: "node",
        marker_files: &["package.json"],
        target_dirs: &["node_modules"],
        default_confidence: DevConfidence::High, // if lockfile exists, else Medium
        restore_cmd: "npm install",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 2. Node.js framework caches
    RuleDefinition {
        ecosystem: "node",
        marker_files: &["package.json"],
        target_dirs: &[".next", ".nuxt", ".turbo", ".svelte-kit", ".parcel-cache"],
        default_confidence: DevConfidence::High,
        restore_cmd: "npm run build",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 3. Node.js build outputs (only if in .gitignore)
    RuleDefinition {
        ecosystem: "node",
        marker_files: &["package.json"],
        target_dirs: &["dist", "build", "out"],
        default_confidence: DevConfidence::Medium,
        restore_cmd: "npm run build",
        requires_gitignore: true,
        requires_pyvenv_cfg: false,
    },
    // 4. Rust
    RuleDefinition {
        ecosystem: "rust",
        marker_files: &["Cargo.toml"],
        target_dirs: &["target"],
        default_confidence: DevConfidence::High,
        restore_cmd: "cargo build",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 5. Python virtual environments
    RuleDefinition {
        ecosystem: "python",
        marker_files: &["pyproject.toml", "requirements.txt", "setup.py", "Pipfile"],
        target_dirs: &[".venv", "venv"],
        default_confidence: DevConfidence::High,
        restore_cmd: "python -m venv .venv && pip install -r requirements.txt",
        requires_gitignore: false,
        requires_pyvenv_cfg: true, // BẮT BUỘC có pyvenv.cfg bên trong
    },
    // 6. Python bytecode and test caches
    RuleDefinition {
        ecosystem: "python",
        marker_files: &["pyproject.toml", "requirements.txt", "setup.py", "Pipfile"],
        target_dirs: &[
            "__pycache__",
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".tox",
        ],
        default_confidence: DevConfidence::High,
        restore_cmd: "Tự động tái tạo khi chạy lệnh python",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 7. .NET
    RuleDefinition {
        ecosystem: "dotnet",
        marker_files: &["*.csproj", "*.sln"],
        target_dirs: &["bin", "obj"],
        default_confidence: DevConfidence::High,
        restore_cmd: "dotnet build",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 8. Maven
    RuleDefinition {
        ecosystem: "maven",
        marker_files: &["pom.xml"],
        target_dirs: &["target"],
        default_confidence: DevConfidence::High,
        restore_cmd: "mvn package",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 9. Gradle
    RuleDefinition {
        ecosystem: "gradle",
        marker_files: &["build.gradle", "build.gradle.kts"],
        target_dirs: &["build", ".gradle"],
        default_confidence: DevConfidence::High,
        restore_cmd: "gradle build",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
    // 10. Flutter / Dart (bảo tồn từ bộ luật cũ)
    RuleDefinition {
        ecosystem: "flutter",
        marker_files: &["pubspec.yaml"],
        target_dirs: &[".dart_tool", "build"],
        default_confidence: DevConfidence::High,
        restore_cmd: "flutter pub get && flutter run",
        requires_gitignore: false,
        requires_pyvenv_cfg: false,
    },
];

pub static NODE_LOCKFILES: &[&str] = &[
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
];

pub static PYTHON_STRONG_LOCKFILES: &[&str] = &["uv.lock", "poetry.lock", "Pipfile.lock"];

pub static PYTHON_DEP_MANIFESTS: &[&str] = &[
    "requirements.txt",
    "pyproject.toml",
    "Pipfile",
    "Pipfile.lock",
    "poetry.lock",
    "uv.lock",
];

/// Classifies an artifact into Level 1 (Tỉa nhẹ - auto-regenerated cache, keeps libraries)
/// or Level 2 (Đóng băng - dependencies or full build output).
pub fn classify_artifact_level(ecosystem: &str, rel_path: &str) -> u8 {
    let norm = rel_path.replace('\\', "/").to_lowercase();
    match ecosystem {
        "rust" => {
            if norm.ends_with("/incremental") || norm == "incremental" {
                1
            } else {
                2
            }
        }
        "node" => {
            if norm == ".next/cache"
                || norm == ".nuxt"
                || norm == ".turbo"
                || norm == ".svelte-kit"
                || norm == ".parcel-cache"
            {
                1
            } else {
                2
            }
        }
        "python"
            if norm == "__pycache__"
                || norm == ".pytest_cache"
                || norm == ".mypy_cache"
                || norm == ".ruff_cache"
                || norm == ".tox" =>
        {
            1
        }
        _ => 2,
    }
}

/// Returns `(lock_strength, exact_restore_cmd)` for Level 2 freeze safety (G05/B5).
/// `lock_strength` is one of `"strong"`, `"weak"`, `"none"`, `"n/a"`.
pub fn detect_lockfile_info(
    ecosystem: &str,
    proj_root: &Path,
    parent_files: &[String],
) -> (&'static str, &'static str) {
    let has_file = |name: &str| {
        parent_files.iter().any(|f| f.eq_ignore_ascii_case(name)) || proj_root.join(name).exists()
    };

    match ecosystem {
        "rust" => {
            if has_file("Cargo.lock") {
                ("strong", "cargo build --locked")
            } else {
                ("weak", "cargo build")
            }
        }
        "node" => {
            if has_file("pnpm-lock.yaml") {
                ("strong", "pnpm install --frozen-lockfile")
            } else if has_file("package-lock.json") || has_file("npm-shrinkwrap.json") {
                ("strong", "npm ci")
            } else if has_file("yarn.lock") {
                ("strong", "yarn install --immutable")
            } else if has_file("bun.lock") || has_file("bun.lockb") {
                ("strong", "bun install --frozen-lockfile")
            } else {
                ("none", "npm install")
            }
        }
        "python" => {
            if has_file("uv.lock") {
                ("strong", "uv sync --locked")
            } else if has_file("poetry.lock") {
                ("strong", "poetry sync")
            } else if has_file("Pipfile.lock") {
                ("strong", "pipenv sync")
            } else if has_file("requirements.txt") {
                ("weak", "pip install -r requirements.txt")
            } else if has_file("pyproject.toml") {
                ("weak", "pip install -e .")
            } else {
                ("none", "python -m venv .venv")
            }
        }
        _ => ("n/a", ""),
    }
}

/// Parses a minimal .gitignore file content checking if a directory name is ignored.
/// Recognizes lines matching: `name`, `/name`, `name/`, `/name/`.
pub fn is_name_in_gitignore(gitignore_content: &str, dir_name: &str) -> bool {
    let lower_target = dir_name.to_lowercase();
    for line in gitignore_content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let clean = trimmed.trim_start_matches('/').trim_end_matches('/');
        if clean.eq_ignore_ascii_case(&lower_target) {
            return true;
        }
    }
    false
}

/// Checks if a file name matches a rule's marker pattern (e.g. "package.json" or "*.csproj").
pub fn matches_marker(file_name: &str, marker: &str) -> bool {
    if let Some(suffix) = marker.strip_prefix("*.") {
        if let Some(ext) = Path::new(file_name).extension().and_then(|e| e.to_str()) {
            return ext.eq_ignore_ascii_case(suffix);
        }
        false
    } else {
        file_name.eq_ignore_ascii_case(marker)
    }
}

use std::path::Path;

/// Finds an ecosystem rule matching a candidate directory name and the list of marker files in parent directory.
pub fn find_rule_for_target(
    target_name: &str,
    parent_files: &[String],
) -> Option<(&'static RuleDefinition, String)> {
    for rule in ECOSYSTEM_RULES {
        let target_matches = rule
            .target_dirs
            .iter()
            .any(|td| td.eq_ignore_ascii_case(target_name));
        if !target_matches {
            continue;
        }

        for marker in rule.marker_files {
            if let Some(matched_file) = parent_files.iter().find(|f| matches_marker(f, marker)) {
                return Some((rule, matched_file.clone()));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_s06_ac_01_ecosystem_rules_table() {
        assert_eq!(ECOSYSTEM_RULES.len(), 10);

        // Verify Node.js rules
        let node_rule = ECOSYSTEM_RULES
            .iter()
            .find(|r| r.ecosystem == "node" && r.target_dirs.contains(&"node_modules"))
            .unwrap();
        assert_eq!(node_rule.marker_files, &["package.json"]);
        assert_eq!(node_rule.restore_cmd, "npm install");

        // Verify Rust rule
        let rust_rule = ECOSYSTEM_RULES
            .iter()
            .find(|r| r.ecosystem == "rust")
            .unwrap();
        assert_eq!(rust_rule.marker_files, &["Cargo.toml"]);
        assert_eq!(rust_rule.target_dirs, &["target"]);
        assert_eq!(rust_rule.restore_cmd, "cargo build");

        // Verify Python venv rule
        let py_venv = ECOSYSTEM_RULES
            .iter()
            .find(|r| r.ecosystem == "python" && r.target_dirs.contains(&"venv"))
            .unwrap();
        assert!(py_venv.requires_pyvenv_cfg);

        // Verify .gitignore parsing
        let sample_gitignore = r#"
# Node dependencies
node_modules/
dist
/build/
.env
"#;
        assert!(is_name_in_gitignore(sample_gitignore, "dist"));
        assert!(is_name_in_gitignore(sample_gitignore, "build"));
        assert!(is_name_in_gitignore(sample_gitignore, "node_modules"));
        assert!(!is_name_in_gitignore(sample_gitignore, "src"));
    }
}

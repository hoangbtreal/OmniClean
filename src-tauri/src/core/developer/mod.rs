use serde::Serialize;
use std::fs;
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct DeveloperArtifact {
    pub name: String,
    pub path: String,
    pub size_mb: f64,
    pub artifact_type: String, // BuildOutput, Dependency, Cache
}

#[derive(Serialize, Clone)]
pub struct DeveloperProject {
    pub name: String,
    pub root_path: String,
    pub ecosystem: String, // Nodejs, Python, Rust, Dotnet, Jvm, Flutter
    pub total_cleanable_mb: f64,
    pub artifacts: Vec<DeveloperArtifact>,
}

pub fn scan_developer_projects(root_dir: &str) -> Vec<DeveloperProject> {
    let mut projects = Vec::new();
    let root = Path::new(root_dir);
    if !root.exists() {
        return projects;
    }

    find_projects_recursive(root, 0, 4, &mut projects);
    projects
}

fn find_projects_recursive(
    dir: &Path,
    current_depth: usize,
    max_depth: usize,
    out: &mut Vec<DeveloperProject>,
) {
    if current_depth > max_depth {
        return;
    }

    // 1. Nhận diện loại hệ sinh thái dự án
    let mut detected_eco = None;
    let mut clean_targets = Vec::new();

    if dir.join("Cargo.toml").exists() {
        detected_eco = Some("Rust (Cargo)");
        clean_targets.push(("target", "Build Output (target/)"));
    } else if dir.join("package.json").exists() {
        detected_eco = Some("Node.js / Web");
        clean_targets.push(("node_modules", "Thư viện npm/yarn"));
        clean_targets.push((".next", "Build Cache Next.js"));
        clean_targets.push((".nuxt", "Build Cache Nuxt.js"));
    } else if dir.join("pyproject.toml").exists()
        || dir.join("requirements.txt").exists()
        || dir.join("setup.py").exists()
    {
        detected_eco = Some("Python");
        clean_targets.push(("__pycache__", "Bytecode Cache"));
        clean_targets.push((".pytest_cache", "Test Cache"));
        clean_targets.push((".venv", "Môi trường ảo .venv"));
        clean_targets.push(("venv", "Môi trường ảo venv"));
    } else if dir.join("build.gradle").exists() || dir.join("pom.xml").exists() {
        detected_eco = Some("Java / Kotlin / Gradle");
        clean_targets.push((".gradle", "Gradle Cache"));
        clean_targets.push(("build", "Gradle Build Output"));
    } else if dir.join("pubspec.yaml").exists() {
        detected_eco = Some("Flutter / Dart");
        clean_targets.push((".dart_tool", "Dart Tool Cache"));
        clean_targets.push(("build", "Flutter Build Output"));
    }

    if let Some(eco) = detected_eco {
        let mut artifacts = Vec::new();
        let mut total_bytes = 0u64;

        for (sub_name, desc) in clean_targets {
            let target_path = dir.join(sub_name);
            if target_path.exists() {
                let bytes = crate::cleanup::windows::calculate_dir_size(&target_path);
                if bytes > 1024 * 1024 {
                    // Lớn hơn 1MB
                    total_bytes += bytes;
                    let size_mb = (bytes as f64) / 1_048_576.0;
                    artifacts.push(DeveloperArtifact {
                        name: desc.to_string(),
                        path: target_path.to_string_lossy().into_owned(),
                        size_mb: (size_mb * 100.0).round() / 100.0,
                        artifact_type: sub_name.to_string(),
                    });
                }
            }
        }

        if !artifacts.is_empty() {
            let project_name = dir
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Unknown".to_string());

            let total_mb = (total_bytes as f64) / 1_048_576.0;
            out.push(DeveloperProject {
                name: project_name,
                root_path: dir.to_string_lossy().into_owned(),
                ecosystem: eco.to_string(),
                total_cleanable_mb: (total_mb * 100.0).round() / 100.0,
                artifacts,
            });
            return; // Đã nhận diện dự án thì không quét sâu vào bên trong
        }
    }

    // Tiếp tục duyệt thư mục con nếu chưa phải dự án
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name.starts_with('.')
                    || name == "node_modules"
                    || name == "target"
                    || name == "Windows"
                {
                    continue;
                }
                find_projects_recursive(&p, current_depth + 1, max_depth, out);
            }
        }
    }
}

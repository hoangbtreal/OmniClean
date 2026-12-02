use super::rules::{load_app_knowledge_rules, load_builtin_rules};
use crate::cleanup::safety_shield::SafetyShield;
use crate::cleanup::windows::calculate_dir_size;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanCandidate {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub path: String,
    pub size_bytes: u64,
    pub items_count: usize,
    pub safety_score: u32,
    pub risk_level: String,
    pub is_app_cache: bool,
}

pub fn expand_env_vars(raw: &str) -> Option<PathBuf> {
    let mut result = raw.to_string();
    let vars = [
        ("TEMP", std::env::var("TEMP").ok()),
        ("WINDIR", std::env::var("WINDIR").ok()),
        ("LOCALAPPDATA", std::env::var("LOCALAPPDATA").ok()),
        ("APPDATA", std::env::var("APPDATA").ok()),
        ("PROGRAMDATA", std::env::var("ProgramData").ok()),
    ];

    for (k, v_opt) in &vars {
        let pattern = format!("%{}%", k);
        if result.contains(&pattern) {
            if let Some(v) = v_opt {
                result = result.replace(&pattern, v);
            } else {
                return None;
            }
        }
    }

    Some(PathBuf::from(result))
}

pub fn scan_smart_clean_candidates() -> Vec<CleanCandidate> {
    let shield = SafetyShield::new();
    let mut candidates = Vec::new();
    let mut seen_paths = std::collections::HashSet::new();

    // 1. Quét theo Builtin Rules
    let builtin_rules = load_builtin_rules();
    for rule in builtin_rules {
        if !rule.enabled {
            continue;
        }

        for (idx, pat) in rule.patterns.iter().enumerate() {
            let clean_pat = pat.trim_end_matches("\\*");
            if let Some(target_dir) = expand_env_vars(clean_pat) {
                if target_dir.exists() && !shield.is_system_protected(&target_dir) {
                    let norm_key = target_dir
                        .to_string_lossy()
                        .to_lowercase()
                        .trim_end_matches(['\\', '/'])
                        .to_string();
                    if seen_paths.contains(&norm_key) {
                        continue;
                    }

                    let (size, count) = get_path_metrics(&target_dir);
                    if size > 0 {
                        seen_paths.insert(norm_key);
                        candidates.push(CleanCandidate {
                            id: format!("{}_{}", rule.id, idx),
                            name: rule.name.clone(),
                            description: rule.description.clone(),
                            category: rule.category.clone(),
                            path: target_dir.to_string_lossy().to_string(),
                            size_bytes: size,
                            items_count: count,
                            safety_score: rule.safety_score,
                            risk_level: rule.default_risk.clone(),
                            is_app_cache: false,
                        });
                    }
                }
            }
        }
    }

    // 2. Quét theo App Knowledge Rules (Chrome, Edge, Brave, VSCode, Docker, Spotify, Zalo, Discord, Steam...)
    let app_rules = load_app_knowledge_rules();
    let local_appdata = std::env::var("LOCALAPPDATA").ok();
    let roaming_appdata = std::env::var("APPDATA").ok();

    for app in app_rules {
        // Kiểm tra Local AppData
        if let Some(ref local) = local_appdata {
            for app_rel in &app.local_appdata_paths {
                let base_dir = PathBuf::from(local).join(app_rel);
                if base_dir.exists() {
                    for cache_rel in &app.cache_relative_subpaths {
                        let cache_dir = base_dir.join(cache_rel);
                        if cache_dir.exists() && !shield.is_system_protected(&cache_dir) {
                            let norm_key = cache_dir
                                .to_string_lossy()
                                .to_lowercase()
                                .trim_end_matches(['\\', '/'])
                                .to_string();
                            if seen_paths.contains(&norm_key) {
                                continue;
                            }

                            let (size, count) = get_path_metrics(&cache_dir);
                            if size > 0 {
                                seen_paths.insert(norm_key);
                                candidates.push(CleanCandidate {
                                    id: format!(
                                        "rule.app.{}.{}",
                                        app.app_id,
                                        cache_rel.replace('\\', "_")
                                    ),
                                    name: format!("Cache {}", app.name),
                                    description: format!("Bộ nhớ đệm ứng dụng {}", app.name),
                                    category: "APPLICATION_CACHE".to_string(),
                                    path: cache_dir.to_string_lossy().to_string(),
                                    size_bytes: size,
                                    items_count: count,
                                    safety_score: 95,
                                    risk_level: "SAFE".to_string(),
                                    is_app_cache: true,
                                });
                            }
                        }
                    }
                }
            }
        }

        // Kiểm tra Roaming AppData
        if let Some(ref roaming) = roaming_appdata {
            for app_rel in &app.roaming_appdata_paths {
                let base_dir = PathBuf::from(roaming).join(app_rel);
                if base_dir.exists() {
                    for cache_rel in &app.cache_relative_subpaths {
                        let cache_dir = base_dir.join(cache_rel);
                        if cache_dir.exists() && !shield.is_system_protected(&cache_dir) {
                            let norm_key = cache_dir
                                .to_string_lossy()
                                .to_lowercase()
                                .trim_end_matches(['\\', '/'])
                                .to_string();
                            if seen_paths.contains(&norm_key) {
                                continue;
                            }

                            let (size, count) = get_path_metrics(&cache_dir);
                            if size > 0 {
                                seen_paths.insert(norm_key);
                                candidates.push(CleanCandidate {
                                    id: format!(
                                        "rule.app.roaming.{}.{}",
                                        app.app_id,
                                        cache_rel.replace('\\', "_")
                                    ),
                                    name: format!("Cache Roaming {}", app.name),
                                    description: format!("Bộ nhớ đệm Roaming của {}", app.name),
                                    category: "APPLICATION_CACHE".to_string(),
                                    path: cache_dir.to_string_lossy().to_string(),
                                    size_bytes: size,
                                    items_count: count,
                                    safety_score: 95,
                                    risk_level: "SAFE".to_string(),
                                    is_app_cache: true,
                                });
                            }
                        }
                    }
                }
            }
        }
    }

    candidates
}

fn get_path_metrics(path: &Path) -> (u64, usize) {
    if path.is_file() {
        if let Ok(m) = path.metadata() {
            return (m.len(), 1);
        }
        return (0, 0);
    }

    let mut count = 0;
    if let Ok(entries) = std::fs::read_dir(path) {
        for e in entries.filter_map(|e| e.ok()) {
            if let Ok(ft) = e.file_type() {
                if !ft.is_symlink() {
                    count += 1;
                }
            }
        }
    }

    let size = calculate_dir_size(path);
    (size, count)
}

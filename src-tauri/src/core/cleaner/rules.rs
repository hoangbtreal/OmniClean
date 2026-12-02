use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuiltinRule {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub ecosystem: Option<String>,
    pub patterns: Vec<String>,
    pub exclusions: Vec<String>,
    pub default_risk: String,
    pub safety_score: u32,
    pub min_age_days: u32,
    pub is_builtin: bool,
    pub enabled: bool,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppKnowledgeRule {
    pub app_id: String,
    pub name: String,
    pub name_patterns: Vec<String>,
    pub publisher_patterns: Vec<String>,
    pub local_appdata_paths: Vec<String>,
    pub roaming_appdata_paths: Vec<String>,
    pub programdata_paths: Vec<String>,
    pub cache_relative_subpaths: Vec<String>,
    pub log_relative_subpaths: Vec<String>,
    pub user_data_subpaths: Vec<String>,
}

pub fn load_builtin_rules() -> Vec<BuiltinRule> {
    const RAW: &str = include_str!("data/builtin_rules.json");
    serde_json::from_str(RAW).unwrap_or_default()
}

pub fn load_app_knowledge_rules() -> Vec<AppKnowledgeRule> {
    const RAW: &str = include_str!("data/app_knowledge_rules.json");
    serde_json::from_str(RAW).unwrap_or_default()
}

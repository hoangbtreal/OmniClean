use blake3::Hasher;
use rayon::prelude::*;
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Serialize, Clone)]
pub struct DuplicateGroup {
    pub file_size: u64,
    pub paths: Vec<String>,
}

fn collect_files(dir: &Path, file_map: &mut HashMap<u64, Vec<PathBuf>>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if path.is_dir() {
                if path.ends_with("target") || path.ends_with(".git") {
                    continue;
                }
                collect_files(&path, file_map);
            } else if let Ok(metadata) = fs::metadata(&path) {
                let size = metadata.len();
                if size > 0 {
                    file_map.entry(size).or_insert_with(Vec::new).push(path);
                }
            }
        }
    }
}

fn hash_first_4kb(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut buffer = [0; 4096];
    let bytes_read = file.read(&mut buffer).ok()?;
    let mut hasher = Hasher::new();
    hasher.update(&buffer[..bytes_read]);
    Some(hasher.finalize().to_hex().to_string())
}

fn hash_full_file(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Hasher::new();
    let mut buffer = [0; 65536];
    while let Ok(bytes_read) = file.read(&mut buffer) {
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }
    Some(hasher.finalize().to_hex().to_string())
}

pub fn scan_duplicates(target_dir: &str) -> Vec<DuplicateGroup> {
    let mut size_groups = HashMap::new();
    collect_files(Path::new(target_dir), &mut size_groups);

    let potential_duplicates: Vec<Vec<PathBuf>> = size_groups
        .into_values()
        .filter(|paths| paths.len() > 1)
        .collect();

    let final_duplicates = Arc::new(Mutex::new(HashMap::<String, Vec<PathBuf>>::new()));

    potential_duplicates.into_par_iter().for_each(|paths| {
        let mut prefix_map = HashMap::new();
        for path in paths {
            if let Some(prefix_hash) = hash_first_4kb(&path) {
                prefix_map
                    .entry(prefix_hash)
                    .or_insert_with(Vec::new)
                    .push(path);
            }
        }
        for paths_with_same_prefix in prefix_map.into_values().filter(|p| p.len() > 1) {
            for path in paths_with_same_prefix {
                if let Some(full_hash) = hash_full_file(&path) {
                    let mut lock = final_duplicates.lock().unwrap();
                    lock.entry(full_hash).or_insert_with(Vec::new).push(path);
                }
            }
        }
    });

    let lock = final_duplicates.lock().unwrap();
    lock.iter()
        .filter(|(_, paths)| paths.len() > 1)
        .map(|(_, paths)| {
            let file_size = fs::metadata(&paths[0]).map(|m| m.len()).unwrap_or(0);
            DuplicateGroup {
                file_size,
                paths: paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            }
        })
        .collect()
}

use rayon::prelude::*;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Default, Clone, Copy)]
pub struct BenchScanStats {
    pub entries_files: usize,
    pub entries_dirs: usize,
    pub bytes_total: u64,
    pub errors_count: usize,
}

#[derive(Serialize, Clone)]
pub struct FolderNode {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub file_count: usize,
    pub children: Vec<FolderNode>,
}

// Quét thư mục đa luồng bằng Rayon với độ sâu tối đa quy định
pub fn scan_directory_tree(dir: &Path, current_depth: usize, max_depth: usize) -> FolderNode {
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned());

    let mut total_size = 0u64;
    let mut file_count = 0usize;
    let mut sub_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.filter_map(|e| e.ok()) {
            let path = entry.path();
            if let Ok(file_type) = entry.file_type() {
                if file_type.is_symlink() {
                    continue; // Chống lặp vô tận
                }
                if file_type.is_dir() {
                    sub_dirs.push(path);
                } else if let Ok(metadata) = entry.metadata() {
                    total_size += metadata.len();
                    file_count += 1;
                }
            }
        }
    }

    let children: Vec<FolderNode> = if current_depth < max_depth {
        sub_dirs
            .into_par_iter()
            .map(|sub_path| scan_directory_tree(&sub_path, current_depth + 1, max_depth))
            .collect()
    } else {
        // Nếu chạm độ sâu giới hạn, tính kích thước tổng cộng mà không tạo thêm nút con
        sub_dirs
            .into_par_iter()
            .map(|sub_path| {
                let s_name = sub_path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| sub_path.to_string_lossy().into_owned());
                let s_size = crate::cleanup::windows::calculate_dir_size(&sub_path);
                FolderNode {
                    name: s_name,
                    path: sub_path.to_string_lossy().into_owned(),
                    size: s_size,
                    file_count: 0,
                    children: Vec::new(),
                }
            })
            .collect()
    };

    let children_size: u64 = children.iter().map(|c| c.size).sum();
    let children_files: usize = children.iter().map(|c| c.file_count).sum();

    FolderNode {
        name,
        path: dir.to_string_lossy().into_owned(),
        size: total_size + children_size,
        file_count: file_count + children_files,
        children,
    }
}

fn calc_dir_bench_stats(path: &Path) -> BenchScanStats {
    let mut stats = BenchScanStats::default();
    let entries = match fs::read_dir(path) {
        Ok(e) => e,
        Err(_) => {
            stats.errors_count += 1;
            return stats;
        }
    };

    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(_) => {
                stats.errors_count += 1;
                continue;
            }
        };
        let p = entry.path();
        if let Ok(file_type) = entry.file_type() {
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if p.ends_with("target") || p.ends_with(".git") {
                    continue;
                }
                stats.entries_dirs += 1;
                let sub = calc_dir_bench_stats(&p);
                stats.entries_files += sub.entries_files;
                stats.entries_dirs += sub.entries_dirs;
                stats.bytes_total += sub.bytes_total;
                stats.errors_count += sub.errors_count;
            } else if let Ok(metadata) = entry.metadata() {
                stats.bytes_total += metadata.len();
                stats.entries_files += 1;
            } else {
                stats.errors_count += 1;
            }
        } else {
            stats.errors_count += 1;
        }
    }
    stats
}

/// Instrumented variant used only when `MYOFFICE_BENCH=1` is set.
pub fn scan_directory_tree_with_bench_stats(
    dir: &Path,
    current_depth: usize,
    max_depth: usize,
    on_first_progress: &(dyn Fn() + Sync),
) -> (FolderNode, BenchScanStats) {
    let name = dir
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned());

    let mut total_size = 0u64;
    let mut file_count = 0usize;
    let mut errors_count = 0usize;
    let mut sub_dirs: Vec<PathBuf> = Vec::new();

    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry_res in entries {
                let entry = match entry_res {
                    Ok(e) => e,
                    Err(_) => {
                        errors_count += 1;
                        continue;
                    }
                };
                let path = entry.path();
                if let Ok(file_type) = entry.file_type() {
                    if file_type.is_symlink() {
                        continue;
                    }
                    if file_type.is_dir() {
                        sub_dirs.push(path);
                    } else if let Ok(metadata) = entry.metadata() {
                        total_size += metadata.len();
                        file_count += 1;
                    } else {
                        errors_count += 1;
                    }
                } else {
                    errors_count += 1;
                }
            }
        }
        Err(_) => {
            errors_count += 1;
        }
    }

    if file_count > 0 || errors_count > 0 {
        on_first_progress();
    }

    let child_pairs: Vec<(FolderNode, BenchScanStats)> = if current_depth < max_depth {
        sub_dirs
            .into_par_iter()
            .map(|sub_path| {
                let pair = scan_directory_tree_with_bench_stats(
                    &sub_path,
                    current_depth + 1,
                    max_depth,
                    on_first_progress,
                );
                on_first_progress();
                pair
            })
            .collect()
    } else {
        sub_dirs
            .into_par_iter()
            .map(|sub_path| {
                let s_name = sub_path
                    .file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| sub_path.to_string_lossy().into_owned());
                let sub_stats = calc_dir_bench_stats(&sub_path);
                on_first_progress();
                let node = FolderNode {
                    name: s_name,
                    path: sub_path.to_string_lossy().into_owned(),
                    size: sub_stats.bytes_total,
                    file_count: 0,
                    children: Vec::new(),
                };
                (node, sub_stats)
            })
            .collect()
    };

    let mut children = Vec::with_capacity(child_pairs.len());
    let mut stats = BenchScanStats {
        entries_files: file_count,
        entries_dirs: child_pairs.len(),
        bytes_total: total_size,
        errors_count,
    };

    for (child_node, child_stats) in child_pairs {
        stats.entries_files += child_stats.entries_files;
        stats.entries_dirs += child_stats.entries_dirs;
        stats.bytes_total += child_stats.bytes_total;
        stats.errors_count += child_stats.errors_count;
        children.push(child_node);
    }

    let children_size: u64 = children.iter().map(|c| c.size).sum();
    let children_files: usize = children.iter().map(|c| c.file_count).sum();

    let node = FolderNode {
        name,
        path: dir.to_string_lossy().into_owned(),
        size: total_size + children_size,
        file_count: file_count + children_files,
        children,
    };
    (node, stats)
}

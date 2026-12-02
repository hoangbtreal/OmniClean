//! Deterministic keep rules (R1 to R4) for duplicate groups.

use super::scan::DupMemberRecord;

/// Applies deterministic keep rules R1..R4 to a duplicate group.
/// Marks exactly one member as `keep = true`, rest as `keep = false`.
///
/// Priority:
/// - R1: Located in preferred keep folders (`DupOptions.keep_folders`)
/// - R2: Oldest modified timestamp (`modified_at` smallest)
/// - R3: Shortest path depth (fewest path separators) / shortest path length
/// - R4: Lexicographical order of lowercase normalized path
pub fn apply_keep_rules(members: &mut [DupMemberRecord], keep_folders: &[String]) {
    if members.is_empty() {
        return;
    }

    // Reset keeps
    for m in members.iter_mut() {
        m.keep = false;
    }

    // Hardlinks: A hardlink to an already existing physical file should not be the primary keep
    // if a canonical non-hardlink original is available.

    let mut best_idx = 0;

    for i in 1..members.len() {
        if is_better_keep(&members[i], &members[best_idx], keep_folders) {
            best_idx = i;
        }
    }

    members[best_idx].keep = true;
}

fn is_better_keep(
    candidate: &DupMemberRecord,
    current_best: &DupMemberRecord,
    keep_folders: &[String],
) -> bool {
    let p_cand = candidate.candidate.path.replace('/', "\\").to_lowercase();
    let p_best = current_best
        .candidate
        .path
        .replace('/', "\\")
        .to_lowercase();

    // R1: Keep folder preference
    let cand_in_keep = keep_folders
        .iter()
        .any(|f| p_cand.contains(&f.replace('/', "\\").to_lowercase()));
    let best_in_keep = keep_folders
        .iter()
        .any(|f| p_best.contains(&f.replace('/', "\\").to_lowercase()));

    if cand_in_keep != best_in_keep {
        return cand_in_keep; // true > false
    }

    // Prefer non-hardlink over hardlink if one is a link
    if candidate.is_hardlink != current_best.is_hardlink {
        return !candidate.is_hardlink;
    }

    // R2: Oldest modified_at
    if candidate.candidate.modified_at != current_best.candidate.modified_at {
        return candidate.candidate.modified_at < current_best.candidate.modified_at;
    }

    // R3: Shortest depth (fewest backslashes), then shortest path length
    let cand_depth = p_cand.chars().filter(|&c| c == '\\').count();
    let best_depth = p_best.chars().filter(|&c| c == '\\').count();
    if cand_depth != best_depth {
        return cand_depth < best_depth;
    }

    if p_cand.len() != p_best.len() {
        return p_cand.len() < p_best.len();
    }

    // R4: Lexicographical order
    p_cand < p_best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dedupe::candidate::CandidateFile;

    fn make_test_member(path: &str, mtime: u64, is_hardlink: bool) -> DupMemberRecord {
        DupMemberRecord {
            candidate: CandidateFile {
                entry_id: 1,
                path: path.to_string(),
                size: 1000,
                modified_at: mtime,
                created_at: 500,
                flags: 0,
                file_id: None,
            },
            is_hardlink,
            keep: false,
        }
    }

    #[test]
    fn s05_ac_08_keep_rules_order_and_determinism() {
        // Test R1: folder preference
        let mut group = vec![
            make_test_member(r"C:\Downloads\file.pdf", 100, false),
            make_test_member(r"C:\Archive\file.pdf", 200, false),
        ];
        apply_keep_rules(&mut group, &[r"C:\Archive".to_string()]);
        assert!(!group[0].keep);
        assert!(group[1].keep); // Archive preferred

        // Test R2: oldest modified_at
        let mut group_r2 = vec![
            make_test_member(r"C:\Docs\newer.txt", 200, false),
            make_test_member(r"C:\Docs\older.txt", 100, false),
        ];
        apply_keep_rules(&mut group_r2, &[]);
        assert!(!group_r2[0].keep);
        assert!(group_r2[1].keep); // older preferred

        // Test R3: shortest depth
        let mut group_r3 = vec![
            make_test_member(r"C:\a\b\c\d\file.txt", 100, false),
            make_test_member(r"C:\a\file.txt", 100, false),
        ];
        apply_keep_rules(&mut group_r3, &[]);
        assert!(!group_r3[0].keep);
        assert!(group_r3[1].keep); // shallower preferred

        // Test R4: alphabetical
        let mut group_r4 = vec![
            make_test_member(r"C:\docs\z.txt", 100, false),
            make_test_member(r"C:\docs\a.txt", 100, false),
        ];
        apply_keep_rules(&mut group_r4, &[]);
        assert!(!group_r4[0].keep);
        assert!(group_r4[1].keep); // 'a' preferred over 'z'
    }
}

//! Deterministic flat NTFS image generator for `S02-T03` / `S02-AC-06..08`.
//!
//! Produces a ~1 MiB flat NTFS image (`ntfs_s02.img`) and a matching JSON
//! manifest (`ntfs_s02_manifest.json`) without requiring Administrator rights
//! or external formatting tools.

use std::fs;
use std::path::Path;

use anyhow::{bail, Context, Result};

const SECTOR_SIZE: usize = 512;
const SECTORS_PER_CLUSTER: usize = 8;
const CLUSTER_SIZE: usize = SECTOR_SIZE * SECTORS_PER_CLUSTER; // 4096
const RECORD_SIZE: usize = 1024;
const TOTAL_SECTORS: u64 = 2048; // 1 MiB
const MFT_LCN: u64 = 4;
const ATTRIBUTES_OFFSET: usize = 0x38;

const FILE_ATTR_HIDDEN: u32 = 0x0002;
const FILE_ATTR_SYSTEM: u32 = 0x0004;
const FILE_ATTR_DIRECTORY: u32 = 0x0010;
const FILE_ATTR_ARCHIVE: u32 = 0x0020;
const FILE_ATTR_REPARSE_POINT: u32 = 0x0400;

/// Windows FILETIME for 2026-01-01T00:00:00Z:
/// (11644473600 + 1767225600) * 10_000_000 = 134_116_992_000_000_000
const TEST_FILETIME: u64 = 134_116_992_000_000_000;

fn mft_ref(seq: u16, num: u64) -> u64 {
    (num & 0x0000_FFFF_FFFF_FFFF) | ((seq as u64) << 48)
}

fn align8(n: usize) -> usize {
    (n + 7) & !7
}

fn new_record(number: u32, seq: u16, flags: u16) -> Vec<u8> {
    let mut rec = vec![0u8; RECORD_SIZE];
    rec[0..4].copy_from_slice(b"FILE");
    rec[0x04..0x06].copy_from_slice(&0x30u16.to_le_bytes()); // USA offset
    rec[0x06..0x08].copy_from_slice(&3u16.to_le_bytes()); // USA count (1 + 2 sectors)
    rec[0x10..0x12].copy_from_slice(&seq.to_le_bytes());
    rec[0x12..0x14].copy_from_slice(&1u16.to_le_bytes()); // link count
    rec[0x14..0x16].copy_from_slice(&(ATTRIBUTES_OFFSET as u16).to_le_bytes());
    rec[0x16..0x18].copy_from_slice(&flags.to_le_bytes());
    rec[0x1C..0x20].copy_from_slice(&(RECORD_SIZE as u32).to_le_bytes());
    rec[0x2C..0x30].copy_from_slice(&number.to_le_bytes());
    rec
}

fn finish_record(rec: &mut [u8], end_offset: usize) {
    let end = end_offset;
    rec[end..end + 4].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    let used = (end + 8) as u32;
    rec[0x18..0x1C].copy_from_slice(&used.to_le_bytes());

    let usn: [u8; 2] = [0x01, 0x00];
    let s1 = [rec[510], rec[511]];
    let s2 = [rec[1022], rec[1023]];
    rec[0x30..0x32].copy_from_slice(&usn);
    rec[0x32..0x34].copy_from_slice(&s1);
    rec[0x34..0x36].copy_from_slice(&s2);
    rec[510..512].copy_from_slice(&usn);
    rec[1022..1024].copy_from_slice(&usn);
}

fn add_resident_attr(
    rec: &mut [u8],
    offset: usize,
    attr_type: u32,
    attr_id: u16,
    value: &[u8],
) -> usize {
    let total_len = align8(24 + value.len());
    rec[offset..offset + 4].copy_from_slice(&attr_type.to_le_bytes());
    rec[offset + 4..offset + 8].copy_from_slice(&(total_len as u32).to_le_bytes());
    rec[offset + 8] = 0; // resident
    rec[offset + 14..offset + 16].copy_from_slice(&attr_id.to_le_bytes());
    rec[offset + 16..offset + 20].copy_from_slice(&(value.len() as u32).to_le_bytes());
    rec[offset + 20..offset + 22].copy_from_slice(&24u16.to_le_bytes());
    rec[offset + 24..offset + 24 + value.len()].copy_from_slice(value);
    offset + total_len
}

fn encode_data_run(lcn: u64, cluster_count: u64) -> Vec<u8> {
    let len_bytes = cluster_count.to_le_bytes();
    let lcn_bytes = lcn.to_le_bytes();
    let len_size = len_bytes.iter().rposition(|&b| b != 0).map_or(1, |i| i + 1);
    let lcn_size = lcn_bytes.iter().rposition(|&b| b != 0).map_or(1, |i| i + 1);
    let mut out = Vec::with_capacity(1 + len_size + lcn_size + 1);
    out.push(((lcn_size as u8) << 4) | (len_size as u8));
    out.extend_from_slice(&len_bytes[..len_size]);
    out.extend_from_slice(&lcn_bytes[..lcn_size]);
    out.push(0x00); // end of runlist
    out
}

fn add_nonresident_data(
    rec: &mut [u8],
    offset: usize,
    attr_id: u16,
    lcn: u64,
    data_size: u64,
) -> usize {
    let cluster_count = data_size.div_ceil(CLUSTER_SIZE as u64).max(1);
    let alloc_size = cluster_count * CLUSTER_SIZE as u64;
    let runs = encode_data_run(lcn, cluster_count);
    let total_len = align8(64 + runs.len());

    rec[offset..offset + 4].copy_from_slice(&0x80u32.to_le_bytes()); // $DATA
    rec[offset + 4..offset + 8].copy_from_slice(&(total_len as u32).to_le_bytes());
    rec[offset + 8] = 1; // non-resident
    rec[offset + 14..offset + 16].copy_from_slice(&attr_id.to_le_bytes());
    rec[offset + 16..offset + 24].copy_from_slice(&0u64.to_le_bytes()); // start VCN
    rec[offset + 24..offset + 32].copy_from_slice(&(cluster_count - 1).to_le_bytes()); // last VCN
    rec[offset + 32..offset + 34].copy_from_slice(&64u16.to_le_bytes()); // runlist offset
    rec[offset + 40..offset + 48].copy_from_slice(&alloc_size.to_le_bytes());
    rec[offset + 48..offset + 56].copy_from_slice(&data_size.to_le_bytes());
    rec[offset + 56..offset + 64].copy_from_slice(&data_size.to_le_bytes());
    rec[offset + 64..offset + 64 + runs.len()].copy_from_slice(&runs);
    offset + total_len
}

fn make_std_info(file_attributes: u32) -> Vec<u8> {
    let mut v = vec![0u8; 48];
    v[0..8].copy_from_slice(&TEST_FILETIME.to_le_bytes()); // created
    v[8..16].copy_from_slice(&TEST_FILETIME.to_le_bytes()); // modified
    v[16..24].copy_from_slice(&TEST_FILETIME.to_le_bytes()); // mft_modified
    v[24..32].copy_from_slice(&TEST_FILETIME.to_le_bytes()); // accessed
    v[32..36].copy_from_slice(&file_attributes.to_le_bytes());
    v
}

fn make_file_name(parent: u64, name: &str, file_attributes: u32, data_size: u64) -> Vec<u8> {
    let utf16: Vec<u16> = name.encode_utf16().collect();
    let mut v = vec![0u8; 66 + utf16.len() * 2];
    v[0..8].copy_from_slice(&parent.to_le_bytes());
    v[8..16].copy_from_slice(&TEST_FILETIME.to_le_bytes());
    v[16..24].copy_from_slice(&TEST_FILETIME.to_le_bytes());
    v[24..32].copy_from_slice(&TEST_FILETIME.to_le_bytes());
    v[32..40].copy_from_slice(&TEST_FILETIME.to_le_bytes());
    v[40..48].copy_from_slice(&data_size.to_le_bytes());
    v[48..56].copy_from_slice(&data_size.to_le_bytes());
    v[56..60].copy_from_slice(&file_attributes.to_le_bytes());
    v[64] = utf16.len() as u8;
    v[65] = 1; // Win32 namespace
    for (i, ch) in utf16.iter().enumerate() {
        v[66 + i * 2..68 + i * 2].copy_from_slice(&ch.to_le_bytes());
    }
    v
}

fn make_boot_sector() -> [u8; 512] {
    let mut b = [0u8; 512];
    b[0..3].copy_from_slice(&[0xEB, 0x52, 0x90]);
    b[3..11].copy_from_slice(b"NTFS    ");
    b[11..13].copy_from_slice(&(SECTOR_SIZE as u16).to_le_bytes());
    b[13] = SECTORS_PER_CLUSTER as u8;
    b[21] = 0xF8; // fixed media
    b[40..48].copy_from_slice(&TOTAL_SECTORS.to_le_bytes());
    b[48..56].copy_from_slice(&MFT_LCN.to_le_bytes());
    b[56..64].copy_from_slice(&(MFT_LCN + 16).to_le_bytes());
    b[64] = (-10i8) as u8; // 2^10 = 1024 byte MFT record
    b[68] = (-12i8) as u8; // 4096 byte index block
    b[72..80].copy_from_slice(&0x1234_5678_9ABC_DEF0u64.to_le_bytes());
    b[510] = 0x55;
    b[511] = 0xAA;
    b
}

pub fn build_ntfs_s02_fixture() -> (Vec<u8>, String) {
    let total_records: usize = 40;
    let mft_bytes = total_records * RECORD_SIZE;
    let mft_clusters = (mft_bytes / CLUSTER_SIZE) as u64;
    let mut records: Vec<Vec<u8>> = (0..total_records)
        .map(|i| new_record(i as u32, 1, 0))
        .collect();
    let mut bitmap = vec![0u8; total_records.div_ceil(8)];

    let mut set_live = |idx: usize| {
        bitmap[idx / 8] |= 1 << (idx % 8);
    };

    // Record 5: Root directory `.`
    {
        set_live(5);
        let r = &mut records[5];
        r[0x16..0x18].copy_from_slice(&3u16.to_le_bytes()); // in-use + dir
        let mut off = add_resident_attr(
            r,
            ATTRIBUTES_OFFSET,
            0x10,
            0,
            &make_std_info(FILE_ATTR_DIRECTORY),
        );
        off = add_resident_attr(
            r,
            off,
            0x30,
            1,
            &make_file_name(mft_ref(1, 5), ".", FILE_ATTR_DIRECTORY, 0),
        );
        finish_record(r, off);
    }

    let add_dir = |records: &mut Vec<Vec<u8>>,
                   set_live: &mut dyn FnMut(usize),
                   idx: usize,
                   parent: u64,
                   name: &str,
                   extra_attr: u32| {
        set_live(idx);
        let r = &mut records[idx];
        r[0x16..0x18].copy_from_slice(&3u16.to_le_bytes());
        let attrs = FILE_ATTR_DIRECTORY | extra_attr;
        let mut off = add_resident_attr(r, ATTRIBUTES_OFFSET, 0x10, 0, &make_std_info(attrs));
        off = add_resident_attr(
            r,
            off,
            0x30,
            1,
            &make_file_name(mft_ref(1, parent), name, attrs, 0),
        );
        finish_record(r, off);
    };

    let add_file = |records: &mut Vec<Vec<u8>>,
                    set_live: &mut dyn FnMut(usize),
                    idx: usize,
                    names: &[(u64, &str)],
                    extra_attr: u32,
                    size: u64,
                    lcn: u64,
                    deleted: bool| {
        if !deleted {
            set_live(idx);
        }
        let r = &mut records[idx];
        let rec_flags: u16 = if deleted { 0 } else { 1 };
        r[0x16..0x18].copy_from_slice(&rec_flags.to_le_bytes());
        r[0x12..0x14].copy_from_slice(&(names.len() as u16).to_le_bytes());
        let attrs = FILE_ATTR_ARCHIVE | extra_attr;
        let mut off = add_resident_attr(r, ATTRIBUTES_OFFSET, 0x10, 0, &make_std_info(attrs));
        let mut attr_id = 1u16;
        for &(parent, name) in names {
            off = add_resident_attr(
                r,
                off,
                0x30,
                attr_id,
                &make_file_name(mft_ref(1, parent), name, attrs, size),
            );
            attr_id += 1;
        }
        if size <= 256 {
            let payload = vec![b'x'; size as usize];
            off = add_resident_attr(r, off, 0x80, attr_id, &payload);
        } else {
            off = add_nonresident_data(r, off, attr_id, lcn, size);
        }
        finish_record(r, off);
    };

    // Directories
    add_dir(&mut records, &mut set_live, 24, 5, "sub_dir", 0);
    add_dir(&mut records, &mut set_live, 25, 24, "nested_dir", 0);
    add_dir(
        &mut records,
        &mut set_live,
        29,
        5,
        "junction_dir",
        FILE_ATTR_REPARSE_POINT,
    );

    // Long path chain (> 260 chars total path)
    let seg_a = "long_segment_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"; // 81 chars
    let seg_b = "long_segment_bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"; // 81 chars
    let seg_c = "long_segment_cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc"; // 81 chars
    add_dir(&mut records, &mut set_live, 33, 5, seg_a, 0);
    add_dir(&mut records, &mut set_live, 34, 33, seg_b, 0);
    add_dir(&mut records, &mut set_live, 35, 34, seg_c, 0);

    // Files
    add_file(
        &mut records,
        &mut set_live,
        26,
        &[(24, "Tài_liệu_tiếng_Việt.txt")],
        0,
        1200,
        20,
        false,
    );
    add_file(
        &mut records,
        &mut set_live,
        27,
        &[(25, "🚀_emoji_file.bin")],
        0,
        2500,
        21,
        false,
    );
    // Hardlink: same record 28, primary (24, "alpha_link.dat"), secondary (25, "zeta_link.dat")
    add_file(
        &mut records,
        &mut set_live,
        28,
        &[(24, "alpha_link.dat"), (25, "zeta_link.dat")],
        0,
        4096,
        22,
        false,
    );
    add_file(
        &mut records,
        &mut set_live,
        30,
        &[(5, "hidden.cfg")],
        FILE_ATTR_HIDDEN,
        300,
        23,
        false,
    );
    add_file(
        &mut records,
        &mut set_live,
        31,
        &[(24, "sys.dll")],
        FILE_ATTR_SYSTEM,
        500,
        24,
        false,
    );
    add_file(
        &mut records,
        &mut set_live,
        32,
        &[(5, "empty.txt")],
        0,
        0,
        25,
        false,
    );
    add_file(
        &mut records,
        &mut set_live,
        36,
        &[(35, "deep_long_file_0123456789abcdef.txt")],
        0,
        100,
        26,
        false,
    );
    // Deleted file (must be ignored by MftSource)
    add_file(
        &mut records,
        &mut set_live,
        37,
        &[(5, "deleted_ghost.txt")],
        0,
        9999,
        27,
        true,
    );

    // Record 0: $MFT itself
    {
        set_live(0);
        let r = &mut records[0];
        r[0x16..0x18].copy_from_slice(&1u16.to_le_bytes());
        let mut off = add_resident_attr(
            r,
            ATTRIBUTES_OFFSET,
            0x10,
            0,
            &make_std_info(FILE_ATTR_HIDDEN | FILE_ATTR_SYSTEM),
        );
        off = add_resident_attr(
            r,
            off,
            0x30,
            1,
            &make_file_name(
                mft_ref(1, 5),
                "$MFT",
                FILE_ATTR_HIDDEN | FILE_ATTR_SYSTEM,
                (total_records * RECORD_SIZE) as u64,
            ),
        );
        off = add_nonresident_data(r, off, 2, MFT_LCN, mft_clusters * CLUSTER_SIZE as u64);
        off = add_resident_attr(r, off, 0xB0, 3, &bitmap);
        finish_record(r, off);
    }

    let mut img = vec![0u8; TOTAL_SECTORS as usize * SECTOR_SIZE];
    img[0..512].copy_from_slice(&make_boot_sector());
    let mft_start = (MFT_LCN as usize) * CLUSTER_SIZE;
    for (i, rec) in records.iter().enumerate() {
        let start = mft_start + i * RECORD_SIZE;
        img[start..start + RECORD_SIZE].copy_from_slice(rec);
    }

    let manifest = r#"{
  "fixture": "ntfs_s02",
  "expected_dirs": 7,
  "expected_entry_rows": 8,
  "expected_physical_files": 7,
  "expected_hardlink_secondary": 1,
  "expected_total_bytes": 8696,
  "expected_reparse_dirs": 1,
  "expected_hidden_files": 1,
  "expected_system_files": 1,
  "long_path_min_len": 261
}
"#
    .to_string();

    (img, manifest)
}

pub fn run_ntfs_fixture_gen(args: &[String]) -> Result<()> {
    let mut out_dir: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" {
            i += 1;
            out_dir = args.get(i).cloned();
        } else {
            bail!("unknown arg: {}", args[i]);
        }
        i += 1;
    }
    let dir = Path::new(out_dir.as_deref().unwrap_or("tools/fixtures"));
    fs::create_dir_all(dir).context("create tools/fixtures")?;

    let (img, manifest) = build_ntfs_s02_fixture();
    let img_path = dir.join("ntfs_s02.img");
    let manifest_path = dir.join("ntfs_s02_manifest.json");
    fs::write(&img_path, &img).context("write ntfs_s02.img")?;
    fs::write(&manifest_path, manifest.as_bytes()).context("write ntfs_s02_manifest.json")?;
    println!(
        "Generated {} ({} bytes) and {}",
        img_path.display(),
        img.len(),
        manifest_path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn s02_t03_ntfs_fixture_is_deterministic_and_valid_boot_sector() {
        let (a, ma) = build_ntfs_s02_fixture();
        let (b, mb) = build_ntfs_s02_fixture();
        assert_eq!(a, b);
        assert_eq!(ma, mb);
        assert_eq!(&a[3..11], b"NTFS    ");
        assert_eq!(&a[510..512], &[0x55, 0xAA]);
    }
}

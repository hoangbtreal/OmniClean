//! S11 Acceptance Criteria Test Suite (S11-AC-01 .. S11-AC-12)
#![allow(clippy::disallowed_methods, clippy::unwrap_used)]

use std::fs::{self, File};
use std::io::Write;

use super::history::{read_uninstall_history, record_uninstall_history};
use super::leftovers::{leftovers_make_plan_with_roots, leftovers_scan_with_roots};
use super::list::uninstall_list;
use super::parse::parse_uninstall_command_with;
use super::provider::{compute_app_id, MockUninstallRegistryProvider};
use super::run::{cache_app_metadata, uninstall_plan, uninstall_run_with};
use super::types::{
    AppClass, Confirm, LeftoverConfidence, LeftoverMode, LeftoverSelection, RawUninstallEntry,
    RegHiveScope, UninstallHistoryRecord, UninstallState,
};
use crate::action::execute::execute_plan;
use crate::action::manifest::BatchKind;
use crate::scan::CancelToken;

fn make_entry(
    scope: RegHiveScope,
    key_name: &str,
    display_name: &str,
    publisher: &str,
    install_location: &str,
    uninstall_string: &str,
) -> RawUninstallEntry {
    RawUninstallEntry {
        scope,
        key_name: key_name.to_string(),
        display_name: display_name.to_string(),
        display_version: "1.0.0".to_string(),
        publisher: publisher.to_string(),
        install_date: "20261125".to_string(),
        install_location: install_location.to_string(),
        uninstall_string: uninstall_string.to_string(),
        quiet_uninstall_string: String::new(),
        windows_installer: false,
        system_component: false,
        no_remove: false,
        parent_key_name: String::new(),
        release_type: String::new(),
        estimated_size_kb: Some(2048),
    }
}

#[test]
fn test_s11_ac01_ac03_list_classification_and_no_merge_across_hives() {
    let reg = MockUninstallRegistryProvider::new();

    // Missing DisplayName -> skipped
    reg.add_entry(make_entry(
        RegHiveScope::Hklm64,
        "NoName",
        "",
        "Pub",
        "",
        "u.exe",
    ));
    // Hidden SystemComponent
    let mut sys = make_entry(
        RegHiveScope::Hklm64,
        "SysComp",
        "Windows Core",
        "Microsoft",
        "",
        "u.exe",
    );
    sys.system_component = true;
    reg.add_entry(sys);

    // Hidden Update
    let mut upd = make_entry(
        RegHiveScope::Hklm64,
        "KB1234",
        "Security Update",
        "Microsoft",
        "",
        "u.exe",
    );
    upd.release_type = "Security Update".to_string();
    reg.add_entry(upd);

    // Blocked: WebView2 & Omniclean & NoRemove
    reg.add_entry(make_entry(
        RegHiveScope::Hklm32,
        "WebView2",
        "Microsoft Edge WebView2 Runtime",
        "Microsoft",
        "",
        "u.exe",
    ));
    reg.add_entry(make_entry(
        RegHiveScope::Hklm64,
        "Omniclean",
        "Omniclean",
        "SEMAS",
        "",
        "u.exe",
    ));
    let mut no_rem = make_entry(
        RegHiveScope::Hklm64,
        "LockedApp",
        "Locked App",
        "Vendor",
        "",
        "u.exe",
    );
    no_rem.no_remove = true;
    reg.add_entry(no_rem);

    // Warn: Visual C++ Redistributable
    reg.add_entry(make_entry(
        RegHiveScope::Hklm32,
        "VCRedist",
        "Microsoft Visual C++ 2022 Redistributable",
        "Microsoft",
        "",
        "u.exe",
    ));

    // Normal: Two apps with same DisplayName in HKLM64 and HKCU -> MUST NOT merge!
    reg.add_entry(make_entry(
        RegHiveScope::Hklm64,
        "SameApp_Global",
        "MyApp",
        "Acme",
        "",
        "u.exe",
    ));
    reg.add_entry(make_entry(
        RegHiveScope::Hkcu,
        "SameApp_User",
        "MyApp",
        "Acme",
        "",
        "u.exe",
    ));

    let list_default = uninstall_list(&reg, None, false).unwrap();
    assert_eq!(list_default.len(), 6); // 3 blocked + 1 warn + 2 normal
    assert_eq!(list_default.iter().filter(|a| a.name == "MyApp").count(), 2);
    assert!(list_default
        .iter()
        .any(|a| a.name == "Microsoft Edge WebView2 Runtime" && a.class == AppClass::Blocked));
    assert!(list_default
        .iter()
        .any(|a| a.name == "Omniclean" && a.class == AppClass::Blocked));
    assert!(list_default
        .iter()
        .any(|a| a.name == "Locked App" && a.class == AppClass::Blocked));
    assert!(list_default
        .iter()
        .any(|a| a.name.contains("Visual C++") && a.class == AppClass::Warn));

    let list_with_hidden = uninstall_list(&reg, None, true).unwrap();
    assert_eq!(list_with_hidden.len(), 8);
}

#[test]
fn test_s11_ac04_command_parsing_and_script_blocking() {
    let existing_files = [
        r"C:\Program Files\My App\unins000.exe",
        r"C:\Program Files\Quoted App\uninstall.exe",
        r"D:\Strange\uninst.exe",
    ];
    let file_exists = |p: &std::path::Path| {
        let s = p.to_string_lossy();
        existing_files.iter().any(|&e| e.eq_ignore_ascii_case(&s))
    };

    // 1. Quoted path with args
    let p1 = parse_uninstall_command_with(
        false,
        "K1",
        r#""C:\Program Files\Quoted App\uninstall.exe" /SILENT /NORESTART"#,
        "",
        false,
        file_exists,
    )
    .unwrap();
    assert_eq!(p1.exe, r"C:\Program Files\Quoted App\uninstall.exe");
    assert_eq!(p1.args, "/SILENT /NORESTART");
    assert!(p1.warnings.is_empty());

    // 2. Unquoted path with spaces -> longest prefix match
    let p2 = parse_uninstall_command_with(
        false,
        "K2",
        r"C:\Program Files\My App\unins000.exe /VERYSILENT",
        "",
        false,
        file_exists,
    )
    .unwrap();
    assert_eq!(p2.exe, r"C:\Program Files\My App\unins000.exe");
    assert_eq!(p2.args, "/VERYSILENT");

    // 3. MSI uses /x {GUID} from key_name, even if UninstallString is /I
    let p3 = parse_uninstall_command_with(
        true,
        "{12345678-ABCD-1234-ABCD-1234567890AB}",
        "MsiExec.exe /I{12345678-ABCD-1234-ABCD-1234567890AB}",
        "",
        false,
        file_exists,
    )
    .unwrap();
    assert!(p3.exe.to_lowercase().ends_with("msiexec.exe"));
    assert_eq!(p3.args, "/x {12345678-ABCD-1234-ABCD-1234567890AB}");

    // 4. Unusual path triggers warning
    let p4 = parse_uninstall_command_with(
        false,
        "K4",
        r"D:\Strange\uninst.exe",
        "",
        false,
        file_exists,
    )
    .unwrap();
    assert!(!p4.warnings.is_empty());

    // 5. Script interpreters MUST be blocked (E-UNI-003)
    for bad in [
        r"cmd.exe /c del something",
        r#"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe -enc AAAA"#,
        r"wscript.exe script.vbs",
        r"mshta.exe http://evil.example",
        r"rundll32.exe setupapi.dll,InstallHinfSection",
    ] {
        let err =
            parse_uninstall_command_with(false, "Bad", bad, "", false, file_exists).unwrap_err();
        assert_eq!(err.code(), "E-UNI-003", "Expected E-UNI-003 for '{}'", bad);
    }
}

#[test]
fn test_s11_ac06_uninstall_completion_and_not_completed() {
    let base = std::env::temp_dir().join(format!("s11_ac06_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(&base).unwrap();
    let fake_exe = base.join("uninst.exe");
    File::create(&fake_exe).unwrap();

    let reg = MockUninstallRegistryProvider::new();
    let entry = make_entry(
        RegHiveScope::Hkcu,
        "MyOfficeTestApp",
        "MyOffice Test App",
        "SEMAS",
        base.to_string_lossy().as_ref(),
        &format!("\"{}\"", fake_exe.display()),
    );
    reg.add_entry(entry);

    let app_id = compute_app_id(RegHiveScope::Hkcu, "MyOfficeTestApp");
    let plan1 = uninstall_plan(&reg, &app_id, false).unwrap();

    // Case 1: Key still exists after uninstaller exits -> E-UNI-005 (not_completed)
    let res_still_there = uninstall_run_with(
        &reg,
        &plan1.plan_id,
        &plan1.plan_hash,
        Confirm(true),
        &|_| {},
        |_, _| Ok(()),
    );
    assert_eq!(res_still_there.unwrap_err().code(), "E-UNI-005");

    // Case 2: Key disappears after uninstaller runs -> Done
    let plan2 = uninstall_plan(&reg, &app_id, false).unwrap();
    let reg_clone = reg.clone();
    let states = std::sync::Mutex::new(Vec::new());
    let res_done = uninstall_run_with(
        &reg,
        &plan2.plan_id,
        &plan2.plan_hash,
        Confirm(true),
        &|st| states.lock().unwrap().push(st),
        |_, _| {
            reg_clone.remove_entry(RegHiveScope::Hkcu, "MyOfficeTestApp");
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(res_done.state, UninstallState::Done);
    assert!(res_done.key_removed);
    assert!(states.lock().unwrap().contains(&UninstallState::Done));

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_s11_ac02_ac08_ac09_ac12_leftovers_exact_match_and_s04_vault() {
    let base = std::env::temp_dir().join(format!("s11_ac08_{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);

    let local_appdata = base.join("LocalAppData");
    let roaming_appdata = base.join("RoamingAppData");
    let install_loc = base.join("Programs/Ứng Dụng Tiếng Việt");
    let vault_dir = base.join("vault");
    fs::create_dir_all(&local_appdata).unwrap();
    fs::create_dir_all(&roaming_appdata).unwrap();
    fs::create_dir_all(&install_loc).unwrap();

    // Remaining file in InstallLocation
    File::create(install_loc.join("leftover.dll"))
        .unwrap()
        .write_all(b"12345678")
        .unwrap();

    // Exact match in LocalAppData -> MUST be detected, NOT default_selected, may_contain_user_data = true
    let exact_appdata = local_appdata.join("Ứng Dụng Tiếng Việt");
    fs::create_dir_all(&exact_appdata).unwrap();
    File::create(exact_appdata.join("settings.json"))
        .unwrap()
        .write_all(b"{}")
        .unwrap();

    // Fuzzy/similar folder in LocalAppData -> MUST NOT BE MATCHED!
    let fuzzy_appdata = local_appdata.join("Ứng Dụng Tiếng Việt Pro");
    fs::create_dir_all(&fuzzy_appdata).unwrap();
    File::create(fuzzy_appdata.join("important.db"))
        .unwrap()
        .write_all(b"keepme")
        .unwrap();

    let reg = MockUninstallRegistryProvider::new();
    reg.add_software_key(r"HKCU\SOFTWARE\Ứng Dụng Tiếng Việt");

    let app_id = compute_app_id(RegHiveScope::Hkcu, "VNApp");
    let raw = make_entry(
        RegHiveScope::Hkcu,
        "VNApp",
        "Ứng Dụng Tiếng Việt",
        "Nhà Phát Hành",
        install_loc.to_string_lossy().as_ref(),
        "uninst.exe",
    );
    cache_app_metadata(&app_id, raw);

    let roots = [
        ("LOCALAPPDATA", local_appdata.clone()),
        ("APPDATA", roaming_appdata.clone()),
    ];
    let leftovers = leftovers_scan_with_roots(&reg, &app_id, &roots, None).unwrap();

    assert_eq!(leftovers.candidates.len(), 2);
    assert_eq!(leftovers.registry_remaining.len(), 1);

    let inst_cand = leftovers
        .candidates
        .iter()
        .find(|c| c.confidence == LeftoverConfidence::High)
        .expect("InstallLocation candidate found");
    assert!(inst_cand.default_selected);
    assert!(!inst_cand.may_contain_user_data);
    assert_eq!(inst_cand.bytes, 8);

    let appdata_cand = leftovers
        .candidates
        .iter()
        .find(|c| c.confidence == LeftoverConfidence::Medium)
        .expect("Exact AppData candidate found");
    assert!(!appdata_cand.default_selected);
    assert!(appdata_cand.may_contain_user_data);

    // Fuzzy folder MUST NOT appear
    assert!(!leftovers
        .candidates
        .iter()
        .any(|c| c.path.contains("Tiếng Việt Pro")));

    // S11-AC-09: PurgeInstallDir rejected on AppData; Vault allowed!
    let bad_purge = leftovers_make_plan_with_roots(
        &[LeftoverSelection {
            path: exact_appdata.to_string_lossy().to_string(),
            is_install_location: false,
        }],
        LeftoverMode::PurgeInstallDir,
        &roots,
        Some(vault_dir.clone()),
    );
    assert_eq!(bad_purge.unwrap_err().code(), "E-UNI-006");

    // Outside allowed roots rejected with E-UNI-006
    let outside = leftovers_make_plan_with_roots(
        &[LeftoverSelection {
            path: base.to_string_lossy().to_string(),
            is_install_location: false,
        }],
        LeftoverMode::Vault,
        &roots,
        Some(vault_dir.clone()),
    );
    assert_eq!(outside.unwrap_err().code(), "E-UNI-006");

    // Valid S04 Vault plan & execute
    let plan = leftovers_make_plan_with_roots(
        &[
            LeftoverSelection {
                path: install_loc.to_string_lossy().to_string(),
                is_install_location: true,
            },
            LeftoverSelection {
                path: exact_appdata.to_string_lossy().to_string(),
                is_install_location: false,
            },
        ],
        LeftoverMode::Vault,
        &roots,
        Some(vault_dir.clone()),
    )
    .unwrap();
    assert_eq!(plan.kind, BatchKind::Other);
    let cancel = CancelToken::new();
    let exec = execute_plan(
        &plan.plan_id,
        &plan.plan_hash,
        true,
        &cancel,
        Some(&vault_dir),
        None,
    )
    .unwrap();
    assert_eq!(exec.items_moved, 2);
    assert!(!install_loc.exists());
    assert!(!exact_appdata.exists());
    assert!(fuzzy_appdata.exists()); // untouched!

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_s11_ac11_uninstall_history_atomic_persistence() {
    let dir = std::env::temp_dir().join(format!("s11_ac11_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);

    record_uninstall_history(
        &dir,
        UninstallHistoryRecord {
            id: "u1".to_string(),
            timestamp: 1700000000,
            app_name: "Test App".to_string(),
            version: "1.0".to_string(),
            publisher: "Acme".to_string(),
            full_command: "\"C:\\Program Files\\Test\\uninst.exe\"".to_string(),
            result: UninstallState::Done,
            note: "Không hoàn tác gỡ cài đặt được".to_string(),
        },
    )
    .unwrap();

    let items = read_uninstall_history(&dir).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].app_name, "Test App");

    let _ = fs::remove_dir_all(&dir);
}

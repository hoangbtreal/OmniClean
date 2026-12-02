use std::collections::HashSet;
use std::path::Path;

pub struct SafetyShield {
    protected_names: HashSet<String>,
}

impl SafetyShield {
    pub fn new() -> Self {
        let mut protected_names = HashSet::new();
        let names = [
            "system32",
            "windows",
            "msocache",
            "syswow64",
            "program files",
            "program files (x86)",
            "boot",
            "$recycle.bin",
            "system volume information",
            "recovery",
        ];
        for name in names {
            protected_names.insert(name.to_lowercase());
        }
        Self { protected_names }
    }

    pub fn is_system_protected(&self, path: &Path) -> bool {
        // 1. Kiểm tra nếu là gốc ổ đĩa (C:\, D:\, etc.)
        if let Some(parent) = path.parent() {
            if parent == Path::new("") || parent == path {
                return true;
            }
        } else {
            return true;
        }

        // 2. Kiểm tra tên folder có nằm trong danh sách cấm
        for component in path.components() {
            let comp_str = component.as_os_str().to_string_lossy().to_lowercase();
            if self.protected_names.contains(&comp_str) {
                return true;
            }
        }

        // 3. Kiểm tra biến môi trường hệ thống
        if let Ok(windir) = std::env::var("WINDIR") {
            if path.starts_with(&windir) {
                return true;
            }
        }
        if let Ok(prog) = std::env::var("ProgramFiles") {
            if path.starts_with(&prog) {
                return true;
            }
        }
        if let Ok(prog_x86) = std::env::var("ProgramFiles(x86)") {
            if path.starts_with(&prog_x86) {
                return true;
            }
        }

        false
    }
}

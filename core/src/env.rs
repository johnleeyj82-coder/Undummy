//! 검사할 사용자 폴더와 시스템 폴더, 설치된 프로그램 목록.

use crate::model::Drive;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub downloads: PathBuf,
    pub windows: PathBuf,
    pub system_root: PathBuf,
    pub one_drive: Vec<PathBuf>,
    /// 설치된 프로그램의 이름과 게시자(소문자). 비어 있으면 잔여 파일을 추정하지 않는다.
    pub installed: Vec<String>,
}

impl Env {
    /// 테스트용: 한 폴더를 C 드라이브처럼 꾸민다.
    pub fn at(root: &Path, user: &str) -> Env {
        let home = root.join("Users").join(user);
        Env {
            local: home.join("AppData").join("Local"),
            roaming: home.join("AppData").join("Roaming"),
            downloads: home.join("Downloads"),
            windows: root.join("Windows"),
            system_root: root.to_path_buf(),
            one_drive: vec![home.join("OneDrive")],
            installed: vec![],
            home,
        }
    }

    #[cfg(windows)]
    pub fn detect() -> Env {
        let var = |k: &str, d: PathBuf| std::env::var_os(k).map(PathBuf::from).unwrap_or(d);
        let home = var("USERPROFILE", r"C:\Users\Default".into());
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let mut one_drive = vec![];
        for k in ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"] {
            if let Some(v) = std::env::var_os(k) {
                let v = PathBuf::from(v);
                if !one_drive.contains(&v) {
                    one_drive.push(v);
                }
            }
        }
        Env {
            local: var("LOCALAPPDATA", home.join(r"AppData\Local")),
            roaming: var("APPDATA", home.join(r"AppData\Roaming")),
            downloads: registry::downloads(&home).unwrap_or_else(|| home.join("Downloads")),
            windows: var("SystemRoot", r"C:\Windows".into()),
            system_root: format!("{drive}\\").into(),
            installed: registry::installed(),
            one_drive,
            home,
        }
    }
    #[cfg(not(windows))]
    pub fn detect() -> Env {
        Env::at(Path::new("/tmp/undummy-demo"), "demo")
    }
}

/// 레지스트리는 읽기만 한다.
#[cfg(windows)]
mod registry {
    use std::path::{Path, PathBuf};
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY};
    use winreg::RegKey;

    pub fn downloads(home: &Path) -> Option<PathBuf> {
        let k = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", KEY_READ)
            .ok()?;
        let v: String = k.get_value("{374DE290-123F-4565-9164-39C4925E467B}").ok()?;
        let p = PathBuf::from(v.replace("%USERPROFILE%", &home.to_string_lossy()));
        (p.is_absolute() && p.is_dir()).then_some(p)
    }

    pub fn installed() -> Vec<String> {
        let mut out = vec![];
        let key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
        for (hive, flag) in [
            (HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY),
            (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY),
            (HKEY_CURRENT_USER, KEY_WOW64_64KEY),
        ] {
            let Ok(list) = RegKey::predef(hive).open_subkey_with_flags(key, KEY_READ | flag) else { continue };
            for name in list.enum_keys().flatten() {
                let Ok(app) = list.open_subkey_with_flags(&name, KEY_READ | flag) else { continue };
                out.push(name.to_lowercase());
                for field in ["DisplayName", "Publisher", "InstallLocation"] {
                    if let Ok(v) = app.get_value::<String, _>(field) {
                        if !v.trim().is_empty() {
                            out.push(v.to_lowercase());
                        }
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

pub fn drives(env: &Env) -> Vec<Drive> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    let mut out: Vec<Drive> = disks
        .iter()
        .flat_map(|d| d.iter())
        .filter(|d| !d.is_removable() && d.total_space() > 0)
        .filter(|d| {
            // Google Drive 같은 가상 드라이브는 읽기만 해도 파일을 내려받을 수 있다.
            let n = d.name().to_string_lossy().to_lowercase();
            !n.contains("google drive") && !n.contains("onedrive")
        })
        .map(|d| {
            let root = d.mount_point().to_string_lossy().into_owned();
            Drive {
                system: root.eq_ignore_ascii_case(&env.system_root.to_string_lossy()),
                label: d.name().to_string_lossy().into_owned(),
                total: d.total_space(),
                free: d.available_space(),
                root,
            }
        })
        .collect();
    if cfg!(not(windows)) {
        out.clear();
        out.push(Drive {
            root: env.system_root.to_string_lossy().into_owned(),
            label: String::new(),
            total: 0,
            free: 0,
            system: true,
        });
    }
    out.sort_by(|a, b| b.system.cmp(&a.system).then(a.root.cmp(&b.root)));
    out.dedup_by(|a, b| a.root == b.root);
    out
}

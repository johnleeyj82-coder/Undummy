//! 휴지통. 영구 삭제는 "휴지통 비우기" 한 곳에서만 한다.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct InBin {
    pub original: PathBuf,
    pub deleted_at: i64,
    pub id: String,
}

pub trait Bin: Send + Sync {
    /// 휴지통으로 옮긴다. 옮길 수 없으면 원래 자리에 그대로 두고 이유를 돌려준다.
    fn send(&self, path: &Path) -> Result<(), String>;
    fn list(&self) -> Result<Vec<InBin>, String>;
    /// 원래 자리에 같은 이름이 있으면 덮어쓰지 않고 실패한다.
    fn restore(&self, item: &InBin) -> Result<(), String>;
    /// 이 드라이브의 휴지통에 더 담을 수 있는 용량. 넘치면 Windows가 예전 항목을 영구히 지운다.
    fn room(&self, root: &Path, drive_total: u64) -> u64;
    /// (크기, 개수)
    fn used(&self, root: &Path) -> (u64, u64);
    fn empty(&self, root: &Path) -> Result<(), String>;
}

pub struct SystemBin;

#[cfg(not(windows))]
impl Bin for SystemBin {
    fn send(&self, _: &Path) -> Result<(), String> { Err("Windows에서만 사용할 수 있습니다.".into()) }
    fn list(&self) -> Result<Vec<InBin>, String> { Ok(vec![]) }
    fn restore(&self, _: &InBin) -> Result<(), String> { Err("Windows에서만 사용할 수 있습니다.".into()) }
    fn room(&self, _: &Path, _: u64) -> u64 { 0 }
    fn used(&self, _: &Path) -> (u64, u64) { (0, 0) }
    fn empty(&self, _: &Path) -> Result<(), String> { Err("Windows에서만 사용할 수 있습니다.".into()) }
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;

    #[link(name = "shell32")]
    extern "system" {
        fn SHEmptyRecycleBinW(window: *mut core::ffi::c_void, root: *const u16, flags: u32) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut core::ffi::c_void, model: u32) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumeNameForVolumeMountPointW(root: *const u16, name: *mut u16, len: u32) -> i32;
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    /// 탐색기에서 정한 휴지통 최대 크기(MB). (용량, 바로 삭제 여부)
    fn setting(root: &Path) -> Option<(u64, bool)> {
        let mut buf = [0u16; 64];
        let w = wide(root);
        // SAFETY: 두 버퍼 모두 호출하는 동안 유효하고 길이를 함께 넘긴다.
        if unsafe { GetVolumeNameForVolumeMountPointW(w.as_ptr(), buf.as_mut_ptr(), 64) } == 0 {
            return None;
        }
        let name = String::from_utf16_lossy(&buf);
        let guid = &name[name.find('{')?..=name.find('}')?];
        let k = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume\{guid}"), KEY_READ).ok()?;
        let mb: u32 = k.get_value("MaxCapacity").ok()?;
        let nuke: u32 = k.get_value("NukeOnDelete").unwrap_or(0);
        Some((u64::from(mb) << 20, nuke != 0))
    }

    fn explain(e: trash::Error) -> String {
        if let trash::Error::Os { code, .. } = &e {
            let why = match *code as u32 {
                0x80270022..=0x80270025 | 0x80070020 | 0x80070021 => "다른 프로그램이 사용 중",
                0x80070005 | 0x80270020 | 0x80270021 | 0x80270002 | 0x80270054 => "접근 권한 없음",
                0x80270031 => "휴지통에 담기에는 너무 큼",
                0x80270030 | 0x80270033 => "이 드라이브에서 휴지통을 쓸 수 없음",
                0x80270032 => "경로가 너무 김",
                0x80070002 | 0x80070003 => "이미 없음",
                c => return format!("휴지통으로 옮기지 못함 ({c:#010x})"),
            };
            return why.into();
        }
        match e {
            trash::Error::CouldNotAccess { .. } => "접근 권한 없음".into(),
            trash::Error::RestoreCollision { .. } => "원래 자리에 같은 이름이 있음".into(),
            _ => "처리하지 못함".into(),
        }
    }

    impl Bin for SystemBin {
        fn send(&self, path: &Path) -> Result<(), String> {
            // 휴지통에 담을 수 없으면 영구 삭제로 넘어가지 않고 실패하는 방식만 쓴다.
            trash::delete(path).map_err(explain)?;
            if std::fs::symlink_metadata(path).is_ok() { Err("휴지통으로 옮기지 못함".into()) } else { Ok(()) }
        }
        fn list(&self) -> Result<Vec<InBin>, String> {
            Ok(trash::os_limited::list().map_err(explain)?.into_iter()
                .map(|i| InBin { original: i.original_path(), deleted_at: i.time_deleted, id: i.id.to_string_lossy().into_owned() }).collect())
        }
        fn restore(&self, item: &InBin) -> Result<(), String> {
            if std::fs::symlink_metadata(&item.original).is_ok() {
                return Err("원래 자리에 같은 이름이 있음".into());
            }
            if let Some(dir) = item.original.parent() {
                std::fs::create_dir_all(dir).map_err(|_| "원래 폴더를 다시 만들 수 없음".to_string())?;
            }
            let it = trash::TrashItem {
                id: item.id.clone().into(),
                name: item.original.file_name().unwrap_or_default().into(),
                original_parent: item.original.parent().unwrap_or(&item.original).into(),
                time_deleted: item.deleted_at,
            };
            trash::os_limited::restore_all([it]).map_err(explain)?;
            if std::fs::symlink_metadata(&item.original).is_ok() { Ok(()) } else { Err("복원하지 못함".into()) }
        }
        fn room(&self, root: &Path, drive_total: u64) -> u64 {
            // 설정을 읽을 수 없으면 Windows 기본값(약 5%)보다 작게 잡는다.
            let (max, nuke) = setting(root).unwrap_or((drive_total / 100 * 4, false));
            if nuke { 0 } else { max.saturating_sub(self.used(root).0) }
        }
        fn used(&self, root: &Path) -> (u64, u64) {
            undummy_core::fsx::recycle_bin(root).unwrap_or((0, 0))
        }
        fn empty(&self, root: &Path) -> Result<(), String> {
            if self.used(root).1 == 0 {
                return Ok(());
            }
            let w = wide(root);
            // SAFETY: w는 0으로 끝나는 문자열이다. 7은 Windows 확인 창, 진행 창, 소리를 끈다(앱에서 이미 확인함).
            let hr = unsafe {
                CoInitializeEx(std::ptr::null_mut(), 2);
                SHEmptyRecycleBinW(std::ptr::null_mut(), w.as_ptr(), 7)
            };
            if hr >= 0 { Ok(()) } else { Err(format!("휴지통을 비우지 못했습니다. ({:#010x})", hr as u32)) }
        }
    }
}

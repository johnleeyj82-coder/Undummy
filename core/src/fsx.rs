//! 폴더 읽기. 링크는 따라가지 않고, 클라우드 전용 파일은 내려받지 않는다.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// 디스크에서 실제로 차지하는 크기. 클라우드에만 있는 파일은 0.
    pub size: u64,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub dir: bool,
    pub link: bool,
    /// 내용이 이 컴퓨터에 없는 클라우드 파일. 열면 내려받게 되므로 열지 않는다.
    pub cloud_only: bool,
    pub hidden: bool,
}

impl Entry {
    /// 마지막으로 바뀌거나 이 컴퓨터에 만들어진 시각 중 늦은 쪽.
    pub fn changed(&self) -> Option<i64> {
        self.modified.max(self.created)
    }
}

fn secs(t: std::io::Result<SystemTime>) -> Option<i64> {
    t.ok()?.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs() as i64)
}

pub fn list(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(long(dir))? {
        let Ok(e) = e else { continue };
        let Ok(name) = e.file_name().into_string() else { continue };
        let (Ok(kind), Ok(meta)) = (e.file_type(), e.metadata()) else { continue };
        let mut x = Entry {
            name,
            size: if meta.is_file() { meta.len() } else { 0 },
            modified: secs(meta.modified()),
            created: secs(meta.created()),
            dir: kind.is_dir(),
            link: kind.is_symlink(),
            cloud_only: false,
            hidden: false,
        };
        platform(&mut x, &meta, dir);
        out.push(x);
    }
    Ok(out)
}

/// 파일 하나의 지금 상태.
pub fn one(p: &Path) -> std::io::Result<Entry> {
    let meta = std::fs::symlink_metadata(long(p))?;
    let mut x = Entry {
        name: p.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        size: if meta.is_file() { meta.len() } else { 0 },
        modified: secs(meta.modified()),
        created: secs(meta.created()),
        dir: meta.is_dir(),
        link: meta.file_type().is_symlink(),
        cloud_only: false,
        hidden: false,
    };
    platform(&mut x, &meta, p.parent().unwrap_or(p));
    Ok(x)
}

pub fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// 260자가 넘는 경로도 읽을 수 있게 바꾼다.
#[cfg(windows)]
pub fn long(p: &Path) -> std::path::PathBuf {
    let s = p.to_string_lossy();
    if s.len() < 240 || s.starts_with(r"\\") {
        p.to_path_buf()
    } else {
        format!(r"\\?\{s}").into()
    }
}
#[cfg(not(windows))]
pub fn long(p: &Path) -> std::path::PathBuf {
    p.to_path_buf()
}

#[cfg(not(windows))]
fn platform(_: &mut Entry, _: &std::fs::Metadata, _: &Path) {}

#[cfg(windows)]
fn platform(x: &mut Entry, meta: &std::fs::Metadata, dir: &Path) {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const SPARSE: u32 = 0x200;
    const COMPRESSED: u32 = 0x800;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA: u32 = 0x40_0000;
    let a = meta.file_attributes();
    x.hidden = a & (HIDDEN | SYSTEM) != 0;
    if x.dir {
        return;
    }
    if a & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA) != 0 {
        x.cloud_only = true;
        x.size = 0;
    } else if a & (SPARSE | COMPRESSED) != 0 && x.size > 64 << 10 {
        // 파일마다 따로 물어봐야 해서 느리다. 작은 파일은 차이가 작아 원래 크기를 쓴다.
        if let Some(n) = win::compressed_size(&dir.join(&x.name)) {
            x.size = n;
        }
    }
}

#[cfg(windows)]
mod win {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCompressedFileSizeW(name: *const u16, high: *mut u32) -> u32;
        fn GetLastError() -> u32;
        fn SetLastError(code: u32);
    }

    #[repr(C)]
    struct QueryRbInfo {
        size: u32,
        bytes: i64,
        items: i64,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn SHQueryRecycleBinW(root: *const u16, info: *mut QueryRbInfo) -> i32;
    }

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub fn compressed_size(p: &Path) -> Option<u64> {
        let w = wide(&super::long(p));
        let mut high = 0u32;
        // SAFETY: w는 0으로 끝나는 문자열이고 high는 유효한 쓰기 위치다.
        unsafe {
            SetLastError(0);
            let low = GetCompressedFileSizeW(w.as_ptr(), &mut high);
            if low == u32::MAX && GetLastError() != 0 {
                return None;
            }
            Some((u64::from(high) << 32) | u64::from(low))
        }
    }

    pub fn recycle_bin(root: &Path) -> Option<(u64, u64)> {
        let w = wide(root);
        let mut i = QueryRbInfo { size: std::mem::size_of::<QueryRbInfo>() as u32, bytes: 0, items: 0 };
        // SAFETY: 구조체 크기를 채웠고 두 포인터 모두 호출하는 동안 유효하다.
        let hr = unsafe { SHQueryRecycleBinW(w.as_ptr(), &mut i) };
        (hr == 0).then_some((i.bytes.max(0) as u64, i.items.max(0) as u64))
    }
}

/// 휴지통의 (크기, 개수).
#[cfg(windows)]
pub fn recycle_bin(root: &Path) -> Option<(u64, u64)> {
    win::recycle_bin(root)
}
#[cfg(not(windows))]
pub fn recycle_bin(_: &Path) -> Option<(u64, u64)> {
    None
}

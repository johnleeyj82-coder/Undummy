//! 내용이 같은 파일 찾기. 크기, 일부 해시, 전체 해시 순서로 좁힌다.

use crate::fsx::long;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const PROBE: u64 = 64 << 10;

#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: PathBuf,
    pub size: u64,
    pub changed: Option<i64>,
}

pub trait Watch: Sync {
    fn stopped(&self) -> bool;
    fn picking(&self, total: u64);
    fn picked(&self, path: &Path);
    fn comparing(&self, total: u64);
    fn compared(&self, bytes: u64);
    fn at(&self, path: &Path);
}

fn probe(c: &Candidate) -> Option<blake3::Hash> {
    let mut f = File::open(long(&c.path)).ok()?;
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0u8; PROBE as usize];
    for off in [0, c.size / 2, c.size.saturating_sub(PROBE)] {
        f.seek(SeekFrom::Start(off)).ok()?;
        let n = f.read(&mut buf).ok()?;
        h.update(&buf[..n]);
    }
    Some(h.finalize())
}

fn full(c: &Candidate, w: &dyn Watch) -> Option<blake3::Hash> {
    w.at(&c.path);
    let mut seen = 0u64;
    let r = (|| {
        let mut f = File::open(long(&c.path)).ok()?;
        let mut h = blake3::Hasher::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            if w.stopped() {
                return None;
            }
            let n = f.read(&mut buf).ok()?;
            if n == 0 {
                return (seen == c.size).then(|| h.finalize());
            }
            h.update(&buf[..n]);
            seen += n as u64;
            w.compared(n as u64);
        }
    })();
    w.compared(c.size.saturating_sub(seen));
    r
}

fn regroup(groups: Vec<Vec<Candidate>>, key: impl Fn(&Candidate) -> Option<blake3::Hash> + Sync) -> Vec<Vec<Candidate>> {
    let flat: Vec<(usize, Candidate)> = groups.into_iter().enumerate().flat_map(|(i, g)| g.into_iter().map(move |c| (i, c))).collect();
    let keys: Vec<_> = flat.par_iter().with_max_len(1).map(|(_, c)| key(c)).collect();
    let mut m: HashMap<(usize, blake3::Hash), Vec<Candidate>> = HashMap::new();
    for ((i, c), k) in flat.into_iter().zip(keys) {
        if let Some(k) = k {
            m.entry((i, k)).or_default().push(c);
        }
    }
    m.into_values().filter(|g| g.len() > 1).collect()
}

/// 중단되면 None.
pub fn find(files: Vec<Candidate>, w: &dyn Watch) -> Option<Vec<Vec<Candidate>>> {
    let mut by_size: HashMap<u64, Vec<Candidate>> = HashMap::new();
    for f in files {
        by_size.entry(f.size).or_default().push(f);
    }
    let groups: Vec<_> = by_size.into_values().filter(|g| g.len() > 1).collect();
    w.picking(groups.iter().map(|g| g.len() as u64).sum());
    let groups = regroup(groups, |c| {
        if w.stopped() {
            return None;
        }
        w.picked(&c.path);
        probe(c)
    });
    if w.stopped() {
        return None;
    }
    w.comparing(groups.iter().flatten().map(|c| c.size).sum());
    let mut out = regroup(groups, |c| full(c, w));
    if w.stopped() {
        return None;
    }
    for g in &mut out {
        drop_hard_links(g);
    }
    out.retain(|g| g.len() > 1);
    Some(out)
}

/// 하드 링크는 같은 데이터를 가리키므로 지워도 공간이 늘지 않는다.
fn drop_hard_links(g: &mut Vec<Candidate>) {
    let mut seen = std::collections::HashSet::new();
    g.retain(|c| match file_id(&c.path) {
        Some(id) => seen.insert(id),
        None => true,
    });
}

#[cfg(unix)]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(p).ok()?;
    Some((m.dev(), m.ino()))
}

#[cfg(windows)]
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::windows::io::AsRawHandle;
    #[repr(C)]
    #[derive(Default)]
    struct Info {
        attributes: u32,
        times: [u32; 6],
        volume: u32,
        size: [u32; 2],
        links: u32,
        index: [u32; 2],
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetFileInformationByHandle(h: *mut core::ffi::c_void, i: *mut Info) -> i32;
    }
    let f = File::open(long(p)).ok()?;
    let mut i = Info::default();
    // SAFETY: 열려 있는 파일 핸들과 크기가 맞는 구조체를 넘긴다.
    let ok = unsafe { GetFileInformationByHandle(f.as_raw_handle().cast(), &mut i) };
    (ok != 0).then_some((u64::from(i.volume), (u64::from(i.index[0]) << 32) | u64::from(i.index[1])))
}

fn looks_like_copy(p: &Path) -> bool {
    let s = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    s.contains("복사본") || s.contains("copy") || (s.ends_with(')') && s.contains(" ("))
}

/// 남길 원본을 맨 앞으로 옮긴다: 사본 이름이 아닌 것, 다운로드 밖, 오래된 것 순서.
pub fn keep_first(g: &mut [Candidate], downloads: &Path) {
    g.sort_by_key(|c| (looks_like_copy(&c.path), c.path.starts_with(downloads), c.changed.unwrap_or(i64::MAX), c.path.clone()));
}

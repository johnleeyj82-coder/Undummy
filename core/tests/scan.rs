use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use undummy_core::{env::Env, model::*, Scanner};

const MB: usize = 1 << 20;
const DAY: i64 = 86_400;

fn real_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

/// 만든 날짜는 되돌릴 수 없어서, 스캔 기준 시각을 400일 뒤로 잡고 새 파일만 그 시각에 맞춘다.
struct Fixture {
    dir: tempfile::TempDir,
    env: Env,
    now: i64,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let env = Env::at(dir.path(), "me");
        std::fs::create_dir_all(&env.home).unwrap();
        Fixture { env, dir, now: real_now() + 400 * DAY }
    }
    fn put(&self, base: &Path, rel: &str, len: usize, seed: u8, fresh: bool) -> PathBuf {
        let p = rel.split('/').fold(base.to_path_buf(), |a, s| a.join(s));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![seed; len]).unwrap();
        if fresh {
            let t = UNIX_EPOCH + Duration::from_secs(self.now as u64 - 60);
            std::fs::File::options().write(true).open(&p).unwrap().set_modified(t).unwrap();
        }
        p
    }
    fn drive(&self) -> Drive {
        Drive { root: self.dir.path().to_string_lossy().into(), label: String::new(), total: 0, free: 0, system: true }
    }
    fn scan(&self) -> (Scanner, Report) {
        let s = Scanner::new(self.env.clone());
        let r = s.run_at(self.drive(), self.now).unwrap();
        (s, r)
    }
}

fn get<'a>(r: &'a Report, id: &str) -> Option<&'a Finding> {
    r.findings.iter().find(|f| f.id == id)
}

fn snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, Option<SystemTime>)> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            // 윈도우의 폴더 목록에는 늦게 갱신되는 시각이 들어 있어서 파일마다 직접 읽는다.
            let m = std::fs::metadata(e.path()).unwrap();
            if m.is_dir() { todo.push(e.path()) }
            out.insert(e.path(), (if m.is_dir() { 0 } else { m.len() }, m.modified().ok()));
        }
    }
    out
}

#[test]
fn finds_each_kind_once_and_changes_nothing() {
    let f = Fixture::new();
    let e = &f.env;
    f.put(&e.local, "Temp/old.tmp", 2 * MB, 1, false);
    f.put(&e.local, "Temp/new.tmp", 3 * MB, 1, true);
    f.put(&e.local, "Google/Chrome/User Data/Default/Cache/a", 4 * MB, 2, true);
    f.put(&e.local, "Google/Chrome/User Data/Default/Login Data", MB, 2, true);
    f.put(&e.roaming, "SomeApp/old.log", MB, 3, false);
    f.put(&e.roaming, "SomeApp/new.log", MB, 3, true);
    let keep = f.put(&e.home, "Videos/trip.mp4", 6 * MB, 4, false);
    f.put(&e.downloads, "trip (1).mp4", 6 * MB, 4, false);
    f.put(&e.downloads, "different.mp4", 6 * MB, 5, true);
    f.put(&e.downloads, "setup.exe", 7 * MB, 6, false);
    f.put(&e.downloads, "new-setup.exe", 8 * MB, 6, true);
    f.put(&e.home, "source/old/package.json", 10, 7, false);
    f.put(&e.home, "source/old/node_modules/x/index.js", 2 * MB, 7, true);
    f.put(&e.home, "source/live/package.json", 10, 7, true);
    f.put(&e.home, "source/live/node_modules/x/index.js", 2 * MB, 7, false);
    f.put(&e.home, "Documents/video-archive.mov", 51 * MB, 8, false);
    f.put(&e.windows, "System32/big.dll", 9 * MB, 9, false);
    f.put(f.dir.path(), "Program Files/App/setup.exe", 9 * MB, 9, false);
    let before = snapshot(f.dir.path());
    let (s, r) = f.scan();
    assert_eq!(before, snapshot(f.dir.path()), "스캔이 파일을 바꿨다");

    let size = |id| get(&r, id).map_or(0, |x| x.size / MB as u64);
    assert_eq!(size("temp"), 2);
    assert_eq!(size("browser"), 4);
    assert_eq!(size("logs"), 1);
    assert_eq!(size("duplicates"), 6);
    assert_eq!(size("installers"), 7);
    assert_eq!(size("modules"), 2);
    assert_eq!(size("unused"), 51);
    assert!(!get(&r, "unused").unwrap().counted);
    assert_eq!(r.safe / MB as u64, 7);
    // Windows에서는 실제 휴지통 크기도 더해진다.
    assert_eq!(r.check / MB as u64 - size("bin"), 15);

    let d = get(&r, "duplicates").unwrap();
    assert_eq!(d.items.iter().filter(|i| i.keep).count(), 1);
    assert_eq!(d.items.iter().find(|i| i.keep).unwrap().path, keep.to_string_lossy());

    for x in r.findings.iter().flat_map(|x| &x.items) {
        assert!(!x.path.contains("System32") && !x.path.contains("Program Files"), "{}", x.path);
    }
    assert_eq!(r.zones.iter().map(|z| z.size).sum::<u64>(), r.bytes);
    assert_eq!(r.zones.iter().map(|z| z.dust).sum::<u64>(), r.safe + r.check - get(&r, "bin").map_or(0, |b| b.size));
    assert!(r.zones.iter().all(|z| z.dust <= z.size && !(z.locked && z.dust > 0)));

    let p = s.progress();
    assert_eq!((p.phase, p.pct), ("done", 100.0));
    assert_eq!(p.files, r.files);
}

#[test]
fn map_opens_folders_only_inside_the_drive() {
    let f = Fixture::new();
    f.put(&f.env.home, "Videos/a.mp4", 3 * MB, 1, true);
    f.put(&f.env.home, "Videos/tiny.txt", 100, 1, true);
    let (s, _) = f.scan();
    let v = s.children(&f.env.home.join("Videos").to_string_lossy()).unwrap();
    assert_eq!((v.rows.len(), v.rest), (1, 100));
    assert_eq!(v.parent.unwrap(), f.env.home.to_string_lossy());
    assert!(s.children(&f.drive().root).unwrap().parent.is_none());
    assert!(s.children("/etc").is_none());
}

#[test]
fn leftovers_need_an_installed_list_and_skip_installed_apps() {
    let mut f = Fixture::new();
    f.put(&f.env.roaming, "GoneApp/data.bin", 51 * MB, 1, false);
    f.put(&f.env.roaming, "KakaoTalk/data.bin", 52 * MB, 1, false);
    assert!(get(&f.scan().1, "leftover").is_none());
    f.env.installed = vec!["kakaotalk".into()];
    let r = f.scan().1;
    let l = get(&r, "leftover").unwrap();
    assert!(l.guess && l.items.len() == 1 && l.items[0].path.ends_with("GoneApp"));
}

#[test]
fn cloud_files_are_marked() {
    let f = Fixture::new();
    f.put(&f.env.home, "OneDrive/a.zip", 6 * MB, 1, true);
    f.put(&f.env.home, "Documents/a.zip", 6 * MB, 1, true);
    let r = f.scan().1;
    let d = get(&r, "duplicates").unwrap();
    assert_eq!(d.items.iter().filter(|i| i.cloud).count(), 1);
}

#[cfg(unix)]
#[test]
fn links_are_not_followed_or_counted() {
    let f = Fixture::new();
    let a = f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 1, true);
    std::fs::hard_link(&a, f.env.home.join("Videos/b.mp4")).unwrap();
    std::os::unix::fs::symlink(&f.env.home, f.env.home.join("Videos/loop")).unwrap();
    assert!(get(&f.scan().1, "duplicates").is_none());
}

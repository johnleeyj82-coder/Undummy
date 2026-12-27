//! 테스트용 폴더에서만 지우고 복원한다. Windows에서는 실제 휴지통을 쓴다.
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use undummy_clean::*;
use undummy_core::{env::Env, model::*, Scanner};

const MB: usize = 1 << 20;

/// 휴지통 대신 옆 폴더로 옮긴다.
#[cfg(not(windows))]
struct Fake(PathBuf, std::sync::Mutex<Vec<bin::InBin>>, u64);
#[cfg(not(windows))]
impl Bin for Fake {
    fn send(&self, p: &Path) -> Result<(), String> {
        let mut v = self.1.lock().unwrap();
        let id = self.0.join(v.len().to_string());
        std::fs::rename(p, &id).map_err(|e| e.to_string())?;
        v.push(bin::InBin { original: p.into(), deleted_at: now(), id: id.to_string_lossy().into() });
        Ok(())
    }
    fn list(&self) -> Result<Vec<bin::InBin>, String> { Ok(self.1.lock().unwrap().clone()) }
    fn restore(&self, i: &bin::InBin) -> Result<(), String> {
        if i.original.exists() { return Err("원래 자리에 같은 이름이 있음".into()) }
        std::fs::create_dir_all(i.original.parent().unwrap()).unwrap();
        std::fs::rename(&i.id, &i.original).map_err(|e| e.to_string())?;
        self.1.lock().unwrap().retain(|x| x.id != i.id);
        Ok(())
    }
    fn room(&self, _: &Path, _: u64) -> u64 { self.2 }
    fn used(&self, _: &Path) -> (u64, u64) { (0, self.1.lock().unwrap().len() as u64) }
    fn empty(&self, _: &Path) -> Result<(), String> { self.1.lock().unwrap().clear(); Ok(()) }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

struct Fx { _tmp: tempfile::TempDir, root: PathBuf, env: Env, cleaner: Cleaner }

fn fx(room: u64) -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    // 짧은 이름(RUNNER~1)이 아닌 실제 경로를 쓴다.
    let real = tmp.path().canonicalize().unwrap().to_string_lossy().trim_start_matches(r"\\?\").to_string();
    let root = PathBuf::from(real).join("disk");
    let env = Env::at(&root, "me");
    std::fs::create_dir_all(&env.home).unwrap();
    let data = tmp.path().join("data");
    #[cfg(windows)]
    let bin: Box<dyn Bin> = { let _ = room; Box::new(SystemBin) };
    #[cfg(not(windows))]
    let bin: Box<dyn Bin> = { let b = tmp.path().join("bin"); std::fs::create_dir_all(&b).unwrap(); Box::new(Fake(b, Default::default(), room)) };
    Fx { cleaner: Cleaner::new(env.clone(), bin, &data), _tmp: tmp, root, env }
}

impl Fx {
    fn put(&self, base: &Path, rel: &str, len: usize, seed: u8) -> PathBuf {
        let p = rel.split('/').fold(base.to_path_buf(), |a, s| a.join(s));
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, vec![seed; len]).unwrap();
        p
    }
    fn scan(&self) -> (Scanner, Report) {
        let s = Scanner::new(self.env.clone());
        let total = if cfg!(windows) { 100 << 30 } else { 0 };
        let r = s.run_at(Drive { root: self.root.to_string_lossy().into(), label: String::new(), total, free: total, system: true }, now()).unwrap();
        (s, r)
    }
}

fn pick(f: &str, paths: &[&Path]) -> Pick {
    Pick { finding: f.into(), paths: (!paths.is_empty()).then(|| paths.iter().map(|p| p.to_string_lossy().into()).collect()) }
}

#[test]
fn sends_only_what_was_confirmed_and_restores_it() {
    let f = fx(1 << 40);
    let cache = f.env.local.join("Google").join("Chrome").join("User Data").join("Default").join("Cache");
    let c = f.put(&cache, "data_1", 2 * MB, 1);
    let login = f.put(cache.parent().unwrap(), "Login Data", MB, 9);
    let keep = f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    let copy = f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let (scanner, r) = f.scan();
    let plan = f.cleaner.plan(&r, &[pick("browser", &[]), pick("duplicates", &[])]).unwrap();
    assert_eq!((plan.files, plan.size, plan.fits), (2, 8 * MB as u64, true), "{plan:?}");
    assert!(c.exists() && copy.exists(), "확인 단계에서 옮김");

    assert!(f.cleaner.send(plan.token + 1).is_err());
    let plan = f.cleaner.plan(&r, &[pick("browser", &[]), pick("duplicates", &[])]).unwrap();
    let out = f.cleaner.send(plan.token).unwrap();
    assert!(out.skipped.is_empty(), "{:?}", out.skipped);
    assert_eq!((out.files, out.size), (2, 8 * MB as u64));
    assert!(!c.exists() && !copy.exists());
    assert!(keep.exists() && login.exists() && cache.exists(), "남겨야 할 것을 옮김");
    assert!(f.cleaner.send(plan.token).is_err(), "같은 승인을 두 번 씀");

    scanner.sent(&out.sent);
    let after = scanner.report().unwrap();
    assert!(!after.findings.iter().any(|x| x.id == "browser" || x.id == "duplicates"));

    let h = f.cleaner.history();
    assert_eq!((h.len(), h[0].items.len()), (1, 2));
    assert!(h[0].items.iter().all(|i| i.state == State::Sent));

    // 원래 자리에 새 파일이 생겼으면 덮어쓰지 않는다.
    std::fs::write(&copy, b"new").unwrap();
    let back = f.cleaner.restore(h[0].id, None).unwrap();
    assert_eq!((back.files, back.skipped.len()), (1, 1), "{:?}", back.skipped);
    assert_eq!(std::fs::read(&copy).unwrap(), b"new");
    assert_eq!(std::fs::read(&c).unwrap(), vec![1; 2 * MB]);
    std::fs::remove_file(&copy).unwrap();
    assert_eq!(f.cleaner.restore(h[0].id, None).unwrap().files, 1);
    assert_eq!(std::fs::read(&copy).unwrap(), vec![2; 6 * MB]);
    assert!(f.cleaner.history()[0].items.iter().all(|i| i.state == State::Restored));
}

#[test]
fn changed_files_and_lost_originals_stay() {
    let f = fx(1 << 40);
    let keep = f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    let copy = f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let r = f.scan().1;
    // 확인한 뒤에 원본이 사라지면 사본을 보내지 않는다.
    let plan = f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap();
    std::fs::rename(&keep, keep.with_extension("moved")).unwrap();
    let out = f.cleaner.send(plan.token).unwrap();
    assert!(out.files == 0 && out.skipped.len() == 1 && copy.exists());
    assert!(f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap().parts.is_empty());
    std::fs::rename(keep.with_extension("moved"), &keep).unwrap();
    // 확인한 뒤에 내용이 바뀌어도 보내지 않는다.
    let plan = f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap();
    std::fs::write(&copy, b"edited").unwrap();
    assert_eq!(f.cleaner.send(plan.token).unwrap().files, 0);
    assert_eq!(std::fs::read(&copy).unwrap(), b"edited");
    assert!(f.cleaner.history().is_empty());
}

#[test]
fn never_takes_originals_system_files_or_unlisted_paths() {
    let f = fx(1 << 40);
    let keep = f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let sys = f.put(&f.env.windows, "System32/x.dll", 6 * MB, 3);
    let other = f.put(&f.env.home, "Documents/note.txt", 10, 3);
    let mut r = f.scan().1;
    assert!(f.cleaner.plan(&r, &[pick("duplicates", &[&keep])]).unwrap().parts.is_empty());
    assert!(f.cleaner.plan(&r, &[pick("duplicates", &[&other])]).unwrap().parts.is_empty());
    // 규칙이 잘못돼 목록에 들어가도 막는다.
    let d = r.findings.iter_mut().find(|x| x.id == "duplicates").unwrap();
    let mut bad = d.clone();
    bad.id = "leftover".into();
    bad.items.truncate(1);
    bad.items[0].keep = false;
    bad.items[0].group = None;
    let home = f.env.home.clone();
    for p in [&sys, &f.root, &home, &f.env.downloads, &f.env.local, &f.root.join("Program Files"), &home.join("..").join("me").join("Documents")] {
        std::fs::create_dir_all(if p == &sys { p.parent().unwrap() } else { p }).unwrap();
        bad.items[0].path = p.to_string_lossy().into();
        r.findings = vec![bad.clone()];
        let plan = f.cleaner.plan(&r, &[pick("leftover", &[])]).unwrap();
        assert!(plan.parts.is_empty() && plan.left_out.len() == 1, "{}", p.display());
    }
    bad.grade = Grade::Keep;
    r.findings = vec![bad];
    assert!(f.cleaner.plan(&r, &[pick("leftover", &[])]).is_err());
}

#[cfg(not(windows))]
#[test]
fn refuses_more_than_the_bin_can_hold() {
    let f = fx(MB as u64);
    f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    let copy = f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let r = f.scan().1;
    let plan = f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap();
    assert!(!plan.fits);
    assert!(f.cleaner.send(plan.token).is_err() && copy.exists());
}

#[cfg(windows)]
#[test]
fn files_in_use_stay_in_place() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = fx(0);
    f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    let copy = f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let r = f.scan().1;
    let plan = f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap();
    let hold = std::fs::OpenOptions::new().read(true).share_mode(1).open(&copy).unwrap();
    let out = f.cleaner.send(plan.token).unwrap();
    drop(hold);
    assert!(out.files == 0 && out.skipped.len() == 1 && copy.exists(), "{:?}", out.skipped);
    println!("{:?}", out.skipped);
}

#[test]
fn a_broken_history_file_is_kept_aside() {
    let f = fx(1 << 40);
    let data = f._tmp.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("history.json"), b"{oops").unwrap();
    f.put(&f.env.home, "Videos/a.mp4", 6 * MB, 2);
    f.put(&f.env.downloads, "a (1).mp4", 6 * MB, 2);
    let r = f.scan().1;
    let plan = f.cleaner.plan(&r, &[pick("duplicates", &[])]).unwrap();
    assert_eq!(f.cleaner.send(plan.token).unwrap().files, 1);
    assert_eq!(std::fs::read(data.join("history.broken.json")).unwrap(), b"{oops");
    assert_eq!(f.cleaner.history().len(), 1);

}

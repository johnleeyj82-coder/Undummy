//! 드라이브 하나를 읽어 용량 지도와 정리 후보를 만든다.

use crate::dups::{self, Candidate, Watch};
use crate::env::Env;
use crate::fsx;
use crate::model::*;
use crate::rules::{self, Cache, Kind, DAY, YEAR};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// 이보다 작은 항목은 용량 지도에서 "작은 항목"으로 합친다.
const TINY: u64 = rules::MB;
/// 발견 하나에서 목록으로 보내는 최대 개수. 합계는 전체를 센다.
const LISTED: usize = 2000;
const WEIGHTS: [f64; 4] = [0.05, 0.65, 0.05, 0.25];
const STAGES: [(&str, &str, &str); 4] = [
    ("caches", "캐시 위치 확인", "count"),
    ("read", "파일 크기 읽기", "bytes"),
    ("pick", "중복 후보 찾기", "count"),
    ("compare", "파일 내용 비교", "bytes"),
];

#[derive(Default)]
struct Node {
    name: String,
    size: u64,
    files: u64,
    newest: i64,
    dir: bool,
    kids: Vec<Node>,
}

#[derive(Clone)]
struct Found {
    path: PathBuf,
    size: u64,
    changed: Option<i64>,
}

struct Modules {
    path: PathBuf,
    size: u64,
    files: u64,
    touched: i64,
}

/// 한 폴더를 읽을 때 위쪽 폴더에서 물려받는 정보.
#[derive(Clone, Copy, Default)]
struct Place {
    /// 개인 파일이 있는 곳. 중복, 대용량, 오래된 파일은 여기에서만 찾는다.
    personal: bool,
    /// 개발 프로젝트가 있을 수 있는 곳.
    projects: bool,
    app_data: bool,
    cache: Option<usize>,
}

#[derive(Default)]
struct Finds {
    personal: Mutex<Vec<Found>>,
    logs: Mutex<Vec<Found>>,
    modules: Mutex<Vec<Modules>>,
    denied: AtomicU64,
}

#[derive(Default)]
struct Status {
    phase: Option<&'static str>,
    stage: usize,
    totals: [u64; 4],
    path: String,
    started: Option<Instant>,
    elapsed_ms: u64,
    cancelled: bool,
    error: Option<String>,
    skipped: bool,
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    done: [AtomicU64; 4],
    files: AtomicU64,
    cancel: AtomicBool,
    skip: AtomicBool,
    last: Mutex<Option<(Report, PathBuf, Node)>>,
}

impl Shared {
    fn at(&self, p: &Path) {
        // 표시용이라 잠겨 있으면 이번 경로는 건너뛴다.
        if let Ok(mut s) = self.status.try_lock() {
            s.path = p.to_string_lossy().into_owned();
        }
    }
    fn stage(&self, i: usize, total: u64) {
        let mut s = self.status.lock().unwrap();
        s.stage = i;
        s.totals[i] = total;
    }
}

impl Watch for Shared {
    fn stopped(&self) -> bool {
        self.cancel.load(Relaxed) || self.skip.load(Relaxed)
    }
    fn picking(&self, total: u64) {
        self.stage(2, total);
    }
    fn picked(&self, path: &Path) {
        self.done[2].fetch_add(1, Relaxed);
        self.at(path);
    }
    fn comparing(&self, total: u64) {
        self.stage(3, total);
    }
    fn compared(&self, bytes: u64) {
        self.done[3].fetch_add(bytes, Relaxed);
    }
    fn at(&self, path: &Path) {
        Shared::at(self, path);
    }
}

#[derive(Clone)]
pub struct Scanner {
    env: Arc<Env>,
    shared: Arc<Shared>,
}

impl Scanner {
    pub fn new(env: Env) -> Scanner {
        Scanner { env: Arc::new(env), shared: Arc::default() }
    }

    pub fn env(&self) -> &Env {
        &self.env
    }

    /// 백그라운드에서 스캔을 시작한다. 이미 스캔 중이면 false.
    pub fn start(&self, drive: Drive) -> bool {
        if !self.begin() {
            return false;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.work(drive, now())));
            if r.is_err() {
                me.finish(Some("스캔 중 오류가 발생했습니다.".into()));
            }
        });
        true
    }

    /// 끝날 때까지 기다린다. `now`는 오래된 파일을 판단하는 기준 시각이다.
    pub fn run_at(&self, drive: Drive, now: i64) -> Option<Report> {
        if !self.begin() {
            return None;
        }
        self.work(drive, now);
        self.report()
    }

    fn begin(&self) -> bool {
        let mut s = self.shared.status.lock().unwrap();
        if s.phase == Some("scan") {
            return false;
        }
        *s = Status { phase: Some("scan"), started: Some(Instant::now()), ..Status::default() };
        self.shared.done.iter().for_each(|d| d.store(0, Relaxed));
        self.shared.files.store(0, Relaxed);
        self.shared.cancel.store(false, Relaxed);
        self.shared.skip.store(false, Relaxed);
        true
    }

    fn finish(&self, error: Option<String>) {
        let mut s = self.shared.status.lock().unwrap();
        s.elapsed_ms = s.started.map_or(0, |t| t.elapsed().as_millis() as u64);
        s.cancelled = self.shared.cancel.load(Relaxed);
        s.phase = Some(if s.cancelled || error.is_some() { "idle" } else { "done" });
        s.error = error;
    }

    pub fn cancel(&self) {
        self.shared.cancel.store(true, Relaxed);
    }

    /// 중복 비교만 건너뛰고 나머지 결과를 낸다.
    pub fn skip_compare(&self) {
        if self.shared.status.lock().unwrap().stage >= 2 {
            self.shared.skip.store(true, Relaxed);
        }
    }

    pub fn report(&self) -> Option<Report> {
        self.shared.last.lock().unwrap().as_ref().map(|l| l.0.clone())
    }

    /// 휴지통으로 보낸 파일을 결과에 반영한다. 다시 스캔하지 않아도 목록이 맞는다.
    /// 각 항목은 (발견 id, 경로, 크기, 파일 수).
    pub fn sent(&self, gone: &[(String, String, u64, u64)]) {
        let mut last = self.shared.last.lock().unwrap();
        let Some((r, _, _)) = last.as_mut() else { return };
        for (id, path, size, files) in gone {
            let Some(f) = r.findings.iter_mut().find(|f| f.id == *id) else { continue };
            f.size = f.size.saturating_sub(*size);
            f.count = f.count.saturating_sub(*files);
            if let Some(i) = f.items.iter().position(|i| i.path == *path) {
                f.items.remove(i);
            } else if let Some(i) = f.items.iter_mut().find(|i| Path::new(path).starts_with(&i.path)) {
                i.size = i.size.saturating_sub(*size);
            }
            let copies: HashSet<u32> = f.items.iter().filter(|i| !i.keep).filter_map(|i| i.group).collect();
            f.items.retain(|i| i.group.is_none_or(|g| copies.contains(&g)));
            let counted = f.counted;
            let at = r.zones.iter().position(|z| z.paths.iter().any(|p| Path::new(path).starts_with(p)))
                .or_else(|| r.zones.iter().position(|z| z.id == "rest"));
            if let Some(z) = at {
                r.zones[z].size = r.zones[z].size.saturating_sub(*size);
                if counted {
                    r.zones[z].dust = r.zones[z].dust.saturating_sub(*size);
                }
            }
        }
        r.findings.retain(|f| f.size > 0);
        self.refresh_bin(r);
    }

    /// 휴지통 크기와 남은 공간을 다시 읽는다.
    pub fn refresh(&self) {
        if let Some((r, _, _)) = self.shared.last.lock().unwrap().as_mut() {
            if let Some(d) = crate::env::drives(&self.env).into_iter().find(|d| d.root == r.drive.root && d.total > 0) {
                r.drive = d;
            }
            self.refresh_bin(r);
        }
    }

    fn refresh_bin(&self, r: &mut Report) {
        if let Some((size, count)) = fsx::recycle_bin(Path::new(&r.drive.root)) {
            r.findings.retain(|f| f.id != "bin");
            if size > 0 {
                r.findings.push(bin_finding(Path::new(&r.drive.root), size, count));
                r.findings.sort_by(|a, b| b.size.cmp(&a.size));
            }
        }
        let sum = |g: Grade| r.findings.iter().filter(|f| f.counted && f.grade == g).map(|f| f.size).sum();
        (r.safe, r.check) = (sum(Grade::Safe), sum(Grade::Check));
        let used = r.drive.total.saturating_sub(r.drive.free);
        let shown: u64 = r.zones.iter().filter(|z| z.id != "rest").map(|z| z.size).sum();
        let dusted: u64 = r.zones.iter().filter(|z| z.id != "rest").map(|z| z.dust).sum();
        if let Some(z) = r.zones.iter_mut().find(|z| z.id == "rest") {
            z.size = used.saturating_sub(shown).max(z.size.min(used));
            z.dust = (r.safe + r.check).saturating_sub(dusted).min(z.size);
        }
    }

    pub fn progress(&self) -> Progress {
        let s = self.shared.status.lock().unwrap();
        let phase = s.phase.unwrap_or("idle");
        let mut pct = 0.0;
        let stages = STAGES.iter().enumerate().map(|(i, &(id, title, unit))| {
            let done = self.shared.done[i].load(Relaxed);
            let total = s.totals[i];
            let state = match () {
                _ if phase == "done" && i >= 2 && s.skipped => StageState::Skip,
                _ if phase == "done" || i < s.stage => StageState::Done,
                _ if phase == "scan" && i == s.stage => StageState::Run,
                _ => StageState::Wait,
            };
            // 읽은 양은 사용량과 정확히 같지 않으므로 단계가 끝나기 전에는 99%에서 멈춘다.
            let p = match state {
                StageState::Done | StageState::Skip => 100.0,
                StageState::Run if total > 0 => (done as f64 / total as f64 * 100.0).min(99.0),
                _ => 0.0,
            };
            pct += p * WEIGHTS[i];
            Stage { id, title, unit, state, done, total, pct: p }
        }).collect();
        Progress {
            phase, stages,
            pct: if phase == "done" { 100.0 } else { pct },
            files: self.shared.files.load(Relaxed),
            bytes: self.shared.done[1].load(Relaxed),
            path: s.path.clone(),
            elapsed_ms: if phase == "scan" { s.started.map_or(0, |t| t.elapsed().as_millis() as u64) } else { s.elapsed_ms },
            cancelled: s.cancelled,
            error: s.error.clone(),
        }
    }

    /// 용량 지도에서 폴더 하나를 연다. 스캔한 드라이브 밖의 경로는 None.
    pub fn children(&self, path: &str) -> Option<DirView> {
        let last = self.shared.last.lock().unwrap();
        let (_, root, tree) = last.as_ref()?;
        let path = Path::new(path);
        let mut node = tree;
        for part in path.strip_prefix(root).ok()?.iter() {
            let part = part.to_str()?;
            node = node.kids.iter().find(|k| k.dir && k.name == part)?;
        }
        let mut rows: Vec<DirRow> = node.kids.iter().map(|k| DirRow {
            name: k.name.clone(), path: path.join(&k.name).to_string_lossy().into_owned(), size: k.size, files: k.files, dir: k.dir,
        }).collect();
        rows.sort_by(|a, b| b.size.cmp(&a.size).then(a.name.cmp(&b.name)));
        let shown: u64 = rows.iter().map(|r| r.size).sum();
        Some(DirView {
            path: path.to_string_lossy().into_owned(),
            parent: (path != root).then(|| path.parent().map(|p| p.to_string_lossy().into_owned())).flatten(),
            size: node.size, rest: node.size.saturating_sub(shown), rows,
        })
    }

    fn work(&self, drive: Drive, now: i64) {
        // 대부분 디스크를 기다리는 일이라 코어가 적어도 4개로 나눈다. 깊은 폴더에서 스택이 모자라지 않게 한다.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let pool = rayon::ThreadPoolBuilder::new().num_threads(cores.clamp(4, 8)).stack_size(16 << 20).build();
        match pool {
            Ok(pool) => {
                if let Some(r) = pool.install(|| self.scan(drive, now)) {
                    *self.shared.last.lock().unwrap() = Some(r);
                }
                self.finish(None);
            }
            Err(e) => self.finish(Some(format!("스캔을 시작할 수 없습니다: {e}"))),
        }
    }

    fn scan(&self, mut drive: Drive, now: i64) -> Option<(Report, PathBuf, Node)> {
        let started = Instant::now();
        let sh = &*self.shared;
        let root = PathBuf::from(&drive.root);

        let caches = rules::caches(&self.env);
        sh.stage(0, caches.len() as u64);
        let mut roots: Vec<(usize, PathBuf)> = vec![];
        for (i, c) in caches.iter().enumerate() {
            for r in &c.roots {
                if r.starts_with(&root) && r.is_dir() && !fsx::is_link(r) {
                    roots.push((i, r.clone()));
                }
            }
            sh.done[0].fetch_add(1, Relaxed);
        }

        sh.stage(1, drive.total.saturating_sub(drive.free));
        let walk = Walk {
            env: &self.env, sh, now,
            by_path: roots.iter().enumerate().map(|(i, r)| (key(&r.1), i)).collect(),
            min_age: roots.iter().map(|r| caches[r.0].min_age).collect(),
            sums: roots.iter().map(|_| (AtomicU64::new(0), AtomicU64::new(0))).collect(),
            finds: Finds::default(),
            root: root.clone(),
        };
        let tree = walk.dir(&root, String::new(), Place::default());
        if sh.cancel.load(Relaxed) {
            return None;
        }
        if drive.total == 0 {
            drive.total = tree.size;
        }

        let mut personal = std::mem::take(&mut *walk.finds.personal.lock().unwrap());
        personal.sort_by(|a, b| a.path.cmp(&b.path));
        let same = dups::find(
            personal.iter().map(|f| Candidate { path: f.path.clone(), size: f.size, changed: f.changed }).collect(), sh);
        if sh.cancel.load(Relaxed) {
            return None;
        }
        let compare_skipped = same.is_none();
        sh.status.lock().unwrap().skipped = compare_skipped;

        let findings = self.findings(&drive, &caches, &roots, &walk, &tree, personal, same.unwrap_or_default(), now);
        let sum = |g: Grade| findings.iter().filter(|f| f.counted && f.grade == g).map(|f| f.size).sum();
        let report = Report {
            zones: self.zones(&drive, &root, &tree, &findings),
            safe: sum(Grade::Safe), check: sum(Grade::Check),
            files: tree.files, bytes: tree.size,
            denied: walk.finds.denied.load(Relaxed),
            elapsed_ms: started.elapsed().as_millis() as u64,
            compare_skipped, drive, findings,
        };
        Some((report, root, tree))
    }

    #[allow(clippy::too_many_arguments)]
    fn findings(&self, drive: &Drive, caches: &[Cache], roots: &[(usize, PathBuf)], walk: &Walk, tree: &Node,
                mut personal: Vec<Found>, same: Vec<Vec<Candidate>>, now: i64) -> Vec<Finding> {
        use Grade::*;
        let env = &*self.env;
        let mut out = vec![];
        let item = |path: &Path, size, changed| Item {
            path: path.to_string_lossy().into_owned(), size, changed, group: None, keep: false,
            cloud: env.one_drive.iter().any(|o| path.starts_with(o)),
        };

        for (i, c) in caches.iter().enumerate() {
            let mut f = rules::finding(c.id, c.grade, c.icon, c.title, c.what, c.why, c.effect);
            for (n, (_, path)) in roots.iter().enumerate().filter(|(_, r)| r.0 == i) {
                let size = walk.sums[n].0.load(Relaxed);
                if size > 0 {
                    f.size += size;
                    f.count += walk.sums[n].1.load(Relaxed);
                    f.items.push(item(path, size, None));
                }
            }
            out.push(f);
        }

        let mut logs = std::mem::take(&mut *walk.finds.logs.lock().unwrap());

        // 삭제한 앱의 잔여 파일. 설치 목록을 읽지 못했으면 추정하지 않는다.
        let mut left = rules::finding("leftover", Check, "puzzle-piece", "삭제한 앱의 잔여 파일(추정)",
            "설치된 프로그램 목록에 없는 앱의 데이터 폴더입니다. 180일 넘게 바뀌지 않은 것만 골랐습니다.",
            "앱을 삭제해도 설정과 데이터 폴더는 남는 경우가 많습니다.",
            "설치 없이 쓰는 앱의 데이터일 수 있습니다. 지우면 그 앱의 설정과 저장 내용이 사라집니다.");
        left.guess = true;
        if !env.installed.is_empty() {
            for base in [&env.local, &env.roaming] {
                for n in find(tree, &walk.root, base).map_or(&[][..], |n| &n.kids) {
                    let path = base.join(&n.name);
                    if n.dir && n.size >= rules::UNUSED && n.newest > 0 && now - n.newest > 180 * DAY
                        && !rules::shared_app_dir(&n.name) && !rules::matches_installed(&n.name, &env.installed)
                        && !roots.iter().any(|r| r.1.starts_with(&path)) {
                        logs.retain(|l| !l.path.starts_with(&path));
                        left.size += n.size;
                        left.count += n.files;
                        left.items.push(item(&path, n.size, Some(n.newest)));
                    }
                }
            }
        }
        out.push(left);

        let fill = |mut f: Finding, files: Vec<Found>| {
            f.count = files.len() as u64;
            f.size = files.iter().map(|x| x.size).sum();
            f.items = files.iter().map(|x| item(&x.path, x.size, x.changed)).collect();
            f
        };
        out.push(fill(rules::finding("logs", Safe, "file-text", "오래된 로그",
            "앱이 작동 내용을 적어 둔 기록입니다. 30일 넘은 것만 골랐습니다.",
            "앱을 쓸수록 자동으로 쌓입니다.", "앱과 설정은 그대로입니다. 지난 오류를 분석할 때 쓸 기록만 사라집니다."), logs));

        if let Some((size, count)) = fsx::recycle_bin(&walk.root) {
            out.push(bin_finding(&walk.root, size, count));
        }

        let mut nm = rules::finding("modules", Check, "package", "오래된 프로젝트의 node_modules",
            "개발 프로젝트가 내려받은 라이브러리 폴더입니다. 180일 넘게 작업하지 않은 프로젝트만 골랐습니다.",
            "npm install을 실행하면 프로젝트마다 따로 저장됩니다.",
            "직접 쓴 코드는 지우지 않습니다. 프로젝트를 다시 실행하려면 npm install이 필요합니다.");
        for m in walk.finds.modules.lock().unwrap().iter() {
            if m.size > 0 && m.touched > 0 && now - m.touched > 180 * DAY {
                nm.size += m.size;
                nm.count += m.files;
                nm.items.push(item(&m.path, m.size, Some(m.touched)));
            }
        }
        out.push(nm);

        // 한 파일이 여러 항목에 들어가 용량이 두 번 더해지지 않도록 앞에서 정한 파일은 뺀다.
        let mut dup = rules::finding("duplicates", Check, "copy", "중복 파일",
            "이름이 달라도 내용이 완전히 같은 파일입니다.", "복사하거나 같은 파일을 여러 번 내려받으면 생깁니다.",
            "묶음마다 원본 1개는 남깁니다. 프로그램이 사본 위치를 쓰고 있으면 그 프로그램에서 파일을 찾지 못할 수 있습니다.");
        let mut same = same;
        same.sort_by_key(|g| std::cmp::Reverse(g[0].size * (g.len() as u64 - 1)));
        let mut taken = HashSet::new();
        for (n, g) in same.iter_mut().enumerate() {
            dups::keep_first(g, &env.downloads);
            dup.size += g[0].size * (g.len() as u64 - 1);
            dup.count += g.len() as u64 - 1;
            for (i, c) in g.iter().enumerate() {
                taken.insert(c.path.clone());
                dup.items.push(Item { group: Some(n as u32), keep: i == 0, ..item(&c.path, c.size, c.changed) });
            }
        }
        out.push(dup);
        personal.retain(|f| !taken.contains(&f.path));

        let older = |f: &Found, age: i64| f.changed.is_some_and(|c| now - c > age);
        let (inst, rest): (Vec<_>, Vec<_>) = personal.into_iter().partition(|f| {
            f.path.starts_with(&env.downloads) && f.size >= rules::INSTALLER && older(f, 90 * DAY)
                && rules::kind(&f.path.to_string_lossy()) == Some(Kind::Installer)
        });
        out.push(fill(rules::finding("installers", Check, "download-simple", "오래된 설치 파일",
            "다운로드 폴더에 있는 설치 파일입니다. 받은 지 90일 넘은 것만 골랐습니다.", "프로그램을 설치한 뒤에도 자동으로 지워지지 않습니다.",
            "설치된 프로그램은 그대로 작동합니다. 다시 설치하려면 파일을 새로 받아야 합니다."), inst));

        let (old, rest): (Vec<_>, Vec<_>) = rest.into_iter().partition(|f| f.size >= rules::UNUSED && older(f, YEAR));
        let mut f = fill(rules::finding("unused", Check, "calendar-blank", "1년 넘게 바뀌지 않은 파일",
            "50MB가 넘고 1년 이상 수정되지 않은 파일입니다. 마지막으로 연 날짜는 정확히 알 수 없습니다.", "만들거나 받은 뒤 그대로 둔 파일입니다.",
            "직접 만든 문서, 사진, 영상일 수 있습니다. 하나씩 열어 본 뒤 결정하십시오."), old);
        f.counted = false;
        f.guess = true;
        out.push(f);
        let mut f = fill(rules::finding("large", Check, "arrows-out", "대용량 파일", "500MB가 넘는 파일입니다.",
            "영상, 압축 파일, 프로그램 이미지가 대부분입니다.", "필요한 파일일 수 있습니다. 하나씩 확인한 뒤 결정하십시오."),
            rest.into_iter().filter(|f| f.size >= rules::LARGE).collect());
        f.counted = false;
        out.push(f);

        for (mut f, paths) in rules::keeps(env) {
            for p in paths.iter().filter(|p| p.starts_with(&walk.root)) {
                let (size, files) = match find(tree, &walk.root, p) {
                    Some(n) => (n.size, n.files),
                    None => continue,
                };
                f.size += size;
                f.count += files;
                f.items.push(item(p, size, None));
            }
            out.push(f);
        }

        out.retain(|f| f.size > 0);
        for f in &mut out {
            if f.id != "duplicates" {
                f.items.sort_by_key(|i| std::cmp::Reverse(i.size));
            }
            // 중복은 묶음 중간에서 자르지 않는다.
            if let Some(g) = f.items.get(LISTED).map(|i| i.group) {
                let cut = g.and_then(|g| f.items.iter().position(|i| i.group == Some(g))).filter(|&c| c > 0);
                f.items.truncate(cut.unwrap_or(LISTED));
            }
        }
        debug_assert!(drive.root == walk.root.to_string_lossy());
        out.sort_by(|a, b| b.size.cmp(&a.size));
        out
    }

    /// 홈 화면의 칸. 합계가 드라이브 사용량과 같도록 나머지를 "그 외"로 묶는다.
    fn zones(&self, drive: &Drive, root: &Path, tree: &Node, findings: &[Finding]) -> Vec<Zone> {
        const SHOWN: usize = 7;
        let env = &*self.env;
        let mut groups: Vec<(&str, &str, bool, &str, Vec<PathBuf>)> = vec![
            ("downloads", "다운로드", false, "", vec![env.downloads.clone()]),
            ("videos", "영상", false, "", vec![env.home.join("Videos")]),
            ("photos", "사진", false, "", vec![env.home.join("Pictures")]),
            ("documents", "문서와 바탕 화면", false, "", vec![env.home.join("Documents"), env.home.join("Desktop")]),
            ("cloud", "OneDrive", false, "지우면 다른 기기에서도 사라질 수 있습니다.", env.one_drive.clone()),
            ("appdata", "앱 데이터", false, "", vec![env.home.join("AppData")]),
            ("apps", "설치된 앱", true, "프로그램 파일이라 정리 대상에서 제외", ["Program Files", "Program Files (x86)", "ProgramData"].map(|n| root.join(n)).to_vec()),
            ("windows", "Windows", true, "시스템 파일이라 정리 대상에서 제외", vec![env.windows.clone()]),
        ];
        let known: HashSet<PathBuf> = groups.iter().flat_map(|g| g.4.clone()).collect();
        let mut own: Vec<(String, PathBuf)> = vec![];
        for base in [root, &env.home] {
            for k in find(tree, root, base).map_or(&[][..], |n| &n.kids) {
                let p = base.join(&k.name);
                if k.dir && !known.contains(&p) && !k.name.starts_with('$') && !env.home.starts_with(&p) {
                    own.push((k.name.clone(), p));
                }
            }
        }
        let mut zones: Vec<Zone> = vec![];
        for (id, name, locked, note, paths) in groups.drain(..) {
            // OneDrive 안으로 옮긴 바탕 화면처럼 겹치는 경로는 한 번만 센다.
            let size = paths.iter().filter_map(|p| find(tree, root, p)).map(|n| n.size).sum();
            zones.push(Zone { id: id.into(), name: name.into(), size, dust: 0, locked, path: paths.first().map(|p| p.to_string_lossy().into_owned()), note: note.into(), paths: paths.clone() });
            let z = zones.last_mut().unwrap();
            z.dust = if locked { 0 } else { dust(findings, &paths) };
        }
        for (name, p) in own {
            let size = find(tree, root, &p).map_or(0, |n| n.size);
            zones.push(Zone { id: format!("dir:{name}"), dust: dust(findings, std::slice::from_ref(&p)), path: Some(p.to_string_lossy().into_owned()), name, size, locked: false, note: String::new(), paths: vec![p] });
        }
        zones.retain(|z| z.size > 0);
        zones.sort_by(|a, b| b.size.cmp(&a.size));
        zones.truncate(SHOWN);
        let used = drive.total.saturating_sub(drive.free).max(tree.size);
        let shown: u64 = zones.iter().map(|z| z.size).sum();
        let all: u64 = findings.iter().filter(|f| f.counted).map(|f| f.size).sum();
        let dusted: u64 = zones.iter().map(|z| z.dust).sum();
        if used > shown {
            zones.push(Zone {
                id: "rest".into(), name: "그 외".into(), size: used - shown, dust: all.saturating_sub(dusted).min(used - shown),
                locked: false, path: None, note: "작은 폴더, 휴지통, Windows 예약 공간".into(), paths: vec![],
            });
        }
        zones
    }
}

fn bin_finding(root: &Path, size: u64, count: u64) -> Finding {
    let mut f = rules::finding("bin", Grade::Check, "trash", "휴지통", "이미 삭제해서 휴지통에 들어 있는 파일입니다.",
        "휴지통을 비우기 전까지 용량을 그대로 차지합니다.", "비우면 복원할 수 없습니다.");
    f.size = size;
    f.count = count;
    f.items.push(Item { path: root.join("$Recycle.Bin").to_string_lossy().into_owned(), size, changed: None, group: None, keep: false, cloud: false });
    f
}

/// 이 경로들 안에서 정리 가능한 용량. 목록이 잘린 항목은 비율로 맞춘다.
fn dust(findings: &[Finding], paths: &[PathBuf]) -> u64 {
    findings.iter().filter(|f| f.counted).map(|f| {
        let items = || f.items.iter().filter(|i| !i.keep);
        let all: u64 = items().map(|i| i.size).sum();
        let here: u64 = items().filter(|i| paths.iter().any(|p| Path::new(&i.path).starts_with(p))).map(|i| i.size).sum();
        if all == 0 { 0 } else { (here as u128 * f.size as u128 / all as u128) as u64 }
    }).sum()
}

fn find<'a>(tree: &'a Node, root: &Path, path: &Path) -> Option<&'a Node> {
    let mut n = tree;
    for part in path.strip_prefix(root).ok()?.iter() {
        let part = part.to_str()?;
        n = n.kids.iter().find(|k| same_name(&k.name, part))?;
    }
    Some(n)
}

fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.to_lowercase() == b.to_lowercase() } else { a == b }
}

fn key(p: &Path) -> String {
    let s = p.to_string_lossy();
    if cfg!(windows) { s.to_lowercase() } else { s.into_owned() }
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

struct Walk<'a> {
    env: &'a Env,
    sh: &'a Shared,
    now: i64,
    by_path: HashMap<String, usize>,
    min_age: Vec<i64>,
    sums: Vec<(AtomicU64, AtomicU64)>,
    finds: Finds,
    root: PathBuf,
}

impl Walk<'_> {
    fn dir(&self, path: &Path, name: String, mut at: Place) -> Node {
        let mut node = Node { name, dir: true, ..Node::default() };
        if self.sh.cancel.load(Relaxed) {
            return node;
        }
        self.sh.at(path);
        let entries = match fsx::list(path) {
            Ok(e) => e,
            Err(_) => {
                self.finds.denied.fetch_add(1, Relaxed);
                return node;
            }
        };
        let home = path == self.env.home || path.parent() == Some(&self.env.home) || path == self.env.downloads || path == self.root;
        if at.personal && !home && entries.iter().any(|e| rules::project_marker(&e.name)) {
            at.personal = false; // 프로젝트나 프로그램 폴더 안의 파일은 하나씩 골라내지 않는다.
        }

        let mut dirs = vec![];
        let mut touched = 0;
        for e in entries {
            if e.link {
                continue;
            }
            let changed = e.changed();
            if e.dir {
                dirs.push(e.name);
                continue;
            }
            touched = touched.max(changed.unwrap_or(0));
            node.size += e.size;
            node.files += 1;
            node.newest = node.newest.max(changed.unwrap_or(0));
            self.file(path, &e, changed, at);
            if e.size >= TINY {
                node.kids.push(Node { name: e.name, size: e.size, files: 1, newest: changed.unwrap_or(0), ..Node::default() });
            }
        }
        self.sh.done[1].fetch_add(node.size, Relaxed);
        self.sh.files.fetch_add(node.files, Relaxed);

        let kids: Vec<Node> = dirs.into_par_iter().filter_map(|name| {
            let p = path.join(&name);
            // WinSxS는 대부분 다른 시스템 파일과 같은 데이터를 가리켜서 두 번 세게 된다.
            if name.eq_ignore_ascii_case("WinSxS") && path == self.env.windows {
                return None;
            }
            let modules = at.projects && at.cache.is_none() && name == "node_modules";
            let next = if modules { Place::default() } else { self.place(&p, &name, at) };
            let n = self.dir(&p, name, next);
            if modules {
                self.finds.modules.lock().unwrap().push(Modules { path: p, size: n.size, files: n.files, touched });
            }
            Some(n)
        }).collect();
        for k in kids {
            node.size += k.size;
            node.files += k.files;
            node.newest = node.newest.max(k.newest);
            if k.size >= TINY {
                node.kids.push(k);
            }
        }
        node
    }

    fn place(&self, p: &Path, name: &str, up: Place) -> Place {
        let mut at = up;
        if at.cache.is_none() {
            at.cache = self.by_path.get(&key(p)).copied();
        }
        if at.cache.is_some() {
            return Place { cache: at.cache, ..Place::default() };
        }
        if *p == self.env.local || *p == self.env.roaming {
            return Place { app_data: true, ..Place::default() };
        }
        let e = self.env;
        if *p == e.home || *p == e.downloads {
            return Place { personal: true, projects: true, ..Place::default() };
        }
        // 사용자 폴더의 바깥쪽은 지나가기만 한다. 다른 사용자의 폴더는 보지 않는다.
        if e.home.starts_with(p) || p.parent() == e.home.parent() {
            return Place::default();
        }
        if p.parent() == Some(&self.root) {
            at.personal = true;
            at.projects = true;
        }
        if rules::not_personal(name) {
            at.personal = false;
            at.projects = false;
        }
        at
    }

    fn file(&self, dir: &Path, e: &fsx::Entry, changed: Option<i64>, at: Place) {
        let age = changed.map(|c| self.now - c);
        if let Some(i) = at.cache {
            if self.min_age[i] == 0 || age.is_some_and(|a| a > self.min_age[i]) {
                self.sums[i].0.fetch_add(e.size, Relaxed);
                self.sums[i].1.fetch_add(1, Relaxed);
            }
            return;
        }
        let found = || Found { path: dir.join(&e.name), size: e.size, changed };
        if at.app_data && e.size > 0 && rules::ext(&e.name) == "log" && age.is_some_and(|a| a > 30 * DAY) {
            self.finds.logs.lock().unwrap().push(found());
        } else if at.personal && !e.hidden && !e.cloud_only && e.size >= rules::DUP {
            self.finds.personal.lock().unwrap().push(found());
        }
    }
}

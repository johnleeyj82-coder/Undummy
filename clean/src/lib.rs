//! 승인한 파일을 휴지통으로 보내고, 기록하고, 복원한다.
//!
//! 흐름은 항상 `plan`(목록과 용량 확인) 다음에 `send`(그 목록만 보내기)다.

pub mod bin;
mod history;

pub use bin::{Bin, SystemBin};
pub use history::{Entry, Record, State};

use history::History;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use undummy_core::env::Env;
use undummy_core::fsx;
use undummy_core::model::{Finding, Grade, Report};

/// 확인 화면을 이보다 오래 열어 두면 다시 확인하게 한다.
const VALID: Duration = Duration::from_secs(600);

/// 고른 항목. `paths`가 없으면 그 항목 전체.
#[derive(Clone, Debug, Deserialize)]
pub struct Pick {
    pub finding: String,
    pub paths: Option<Vec<String>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub path: String,
    pub size: u64,
    pub files: u64,
    pub cloud: bool,
    #[serde(skip)]
    newest: i64,
    #[serde(skip)]
    dir: bool,
    /// 앱이 계속 바꾸는 캐시라 마지막 변경 확인을 하지 않는다.
    #[serde(skip)]
    volatile: bool,
    /// 중복 파일에서 반드시 남아 있어야 하는 원본 (경로, 크기, 변경 시각).
    #[serde(skip)]
    survivor: Option<(PathBuf, u64, i64)>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Part {
    pub id: String,
    pub title: String,
    pub grade: Grade,
    pub what: String,
    pub effect: String,
    pub size: u64,
    pub files: u64,
    pub targets: Vec<Target>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub token: u64,
    pub parts: Vec<Part>,
    pub size: u64,
    pub files: u64,
    pub cloud: bool,
    /// 휴지통에 더 담을 수 있는 용량.
    pub room: u64,
    pub fits: bool,
    /// 확인하면서 뺀 항목 (경로, 이유).
    pub left_out: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Work {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    pub path: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub size: u64,
    pub files: u64,
    pub skipped: Vec<(String, String)>,
    pub cancelled: bool,
    #[serde(skip)]
    pub sent: Vec<(String, String, u64, u64)>,
}

pub struct Cleaner {
    env: Env,
    bin: Box<dyn Bin>,
    history: History,
    plan: Mutex<Option<(Plan, Instant, PathBuf, u64)>>,
    token: AtomicU64,
    busy: AtomicBool,
    cancel: AtomicBool,
    work: Mutex<Work>,
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

struct Busy<'a>(&'a Cleaner);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.work.lock().unwrap().running = false;
        self.0.busy.store(false, Relaxed);
    }
}

/// (크기, 파일 수, 가장 최근 변경). 읽지 못한 폴더가 있으면 None.
fn measure(path: &Path) -> Option<(u64, u64, i64)> {
    let mut sum = (0, 0, 0);
    let mut todo = vec![path.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fsx::list(&d).ok()? {
            if e.link {
                continue;
            }
            if e.dir {
                todo.push(d.join(&e.name));
            } else {
                sum.0 += e.size;
                sum.1 += 1;
                sum.2 = sum.2.max(e.changed().unwrap_or(0));
            }
        }
    }
    Some(sum)
}

/// 파일이나 폴더의 지금 상태. 링크는 다루지 않는다.
fn look(path: &Path) -> Result<(u64, u64, i64, bool), &'static str> {
    let e = fsx::one(path).map_err(|_| "이미 없음")?;
    if e.link {
        return Err("다른 위치를 가리키는 링크");
    }
    if e.dir {
        let (s, n, t) = measure(path).ok_or("읽을 수 없는 폴더가 있음")?;
        return Ok((s, n, t, true));
    }
    Ok((e.size, 1, e.changed().unwrap_or(0), false))
}

/// Windows의 폴더 목록에 적힌 시각은 조금 늦게 맞춰진다.
fn near(a: i64, b: i64) -> bool {
    (a - b).abs() <= 2
}

impl Cleaner {
    pub fn new(env: Env, bin: Box<dyn Bin>, data: &Path) -> Cleaner {
        Cleaner {
            env, bin, history: History::new(data.join("history.json")), plan: Mutex::default(),
            token: AtomicU64::new(1), busy: AtomicBool::default(), cancel: AtomicBool::default(), work: Mutex::default(),
        }
    }

    /// 규칙이 틀려도 절대 보내지 않는 위치.
    fn forbidden(&self, p: &Path, root: &Path) -> Option<&'static str> {
        let same = |a: &Path, b: &Path| a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase();
        let under = |a: &Path, b: &Path| a.ancestors().any(|x| same(x, b));
        if !p.is_absolute() || !under(p, root) || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
            return Some("스캔한 드라이브 밖");
        }
        if p.parent().is_none() || under(root, p) || under(&self.env.home, p) {
            return Some("드라이브나 사용자 폴더 전체");
        }
        let top = p.strip_prefix(root).ok().and_then(|r| r.iter().next()).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        if under(p, &self.env.windows) || top.starts_with('$') || matches!(top.as_str(),
            "windows" | "windows.old" | "program files" | "program files (x86)" | "programdata" | "system volume information" | "recovery" | "boot" | "efi"
            | "pagefile.sys" | "hiberfil.sys" | "swapfile.sys" | "bootmgr") {
            return Some("시스템 폴더");
        }
        let e = &self.env;
        let own = ["Desktop", "Documents", "Pictures", "Videos", "Music", "AppData"].map(|n| e.home.join(n));
        if own.iter().chain([&e.local, &e.roaming, &e.downloads]).chain(&e.one_drive).any(|x| same(x, p)) {
            return Some("기본 폴더 전체");
        }
        if p.ancestors().skip(1).take_while(|a| !same(a, root)).any(fsx::is_link) {
            return Some("링크로 연결된 위치");
        }
        None
    }

    /// 보낼 파일을 지금 상태로 다시 확인해 목록을 만든다. 아무것도 옮기지 않는다.
    pub fn plan(&self, report: &Report, picks: &[Pick]) -> Result<Plan, String> {
        let root = PathBuf::from(&report.drive.root);
        let mut left_out = vec![];
        let mut parts = vec![];
        let mut seen = HashSet::new();
        for pick in picks {
            let Some(f) = report.findings.iter().find(|f| f.id == pick.finding) else { continue };
            if f.grade == Grade::Keep || f.id == "bin" {
                return Err("보낼 수 없는 항목입니다.".into());
            }
            let only: Option<HashSet<&str>> = pick.paths.as_ref().map(|p| p.iter().map(String::as_str).collect());
            if only.is_none() && !f.counted {
                return Err("파일을 하나씩 골라야 하는 항목입니다.".into());
            }
            let mut targets = vec![];
            for t in self.targets(f, only.as_ref(), &mut left_out) {
                match self.forbidden(Path::new(&t.path), &root) {
                    Some(why) => left_out.push((t.path, why.into())),
                    None if seen.insert(t.path.clone()) => targets.push(t),
                    None => {}
                }
            }
            if targets.is_empty() {
                continue;
            }
            targets.sort_by_key(|t| std::cmp::Reverse(t.size));
            parts.push(Part {
                id: f.id.clone(), title: f.title.clone(), grade: f.grade, what: f.what.clone(), effect: f.effect.clone(),
                size: targets.iter().map(|t| t.size).sum(), files: targets.iter().map(|t| t.files).sum(), targets,
            });
        }
        parts.sort_by_key(|p| (p.grade, std::cmp::Reverse(p.size)));
        let size = parts.iter().map(|p| p.size).sum();
        let room = self.bin.room(&root, report.drive.total);
        let plan = Plan {
            token: self.token.fetch_add(1, Relaxed), files: parts.iter().map(|p| p.files).sum(),
            cloud: parts.iter().flat_map(|p| &p.targets).any(|t| t.cloud), fits: size <= room, size, room, parts, left_out,
        };
        *self.plan.lock().unwrap() = Some((plan.clone(), Instant::now(), root, report.drive.total));
        Ok(plan)
    }

    fn targets(&self, f: &Finding, only: Option<&HashSet<&str>>, left_out: &mut Vec<(String, String)>) -> Vec<Target> {
        let cache = undummy_core::cache_age(&self.env, &f.id);
        let keep: HashMap<u32, &undummy_core::model::Item> = f.items.iter().filter(|i| i.keep).filter_map(|i| Some((i.group?, i))).collect();
        let mut out = vec![];
        for i in &f.items {
            if i.keep || only.is_some_and(|o| !o.contains(i.path.as_str())) {
                continue;
            }
            let path = PathBuf::from(&i.path);
            let mut add = |path: PathBuf, volatile: bool, want: Option<(u64, Option<i64>)>, min_age: i64| {
                let text = path.to_string_lossy().into_owned();
                match look(&path) {
                    Err(why) => left_out.push((text, why.into())),
                    Ok((size, files, newest, dir)) => {
                        if min_age > 0 && now() - newest < min_age {
                            return; // 최근에 쓴 임시 파일은 조용히 남겨 둔다.
                        }
                        if want.is_some_and(|(s, t)| s != size || t.is_some_and(|t| !near(t, newest))) {
                            left_out.push((text, "스캔한 뒤 바뀜".into()));
                            return;
                        }
                        let mut survivor = None;
                        if let Some(g) = i.group {
                            // 남길 원본이 스캔 때와 똑같이 있을 때만 사본을 보낸다.
                            match keep.get(&g).map(|k| (PathBuf::from(&k.path), k.size, k.changed.unwrap_or(0))) {
                                Some(k) if unchanged(&k) && k.0 != path => survivor = Some(k),
                                _ => {
                                    left_out.push((text, "남길 원본을 확인할 수 없음".into()));
                                    return;
                                }
                            }
                        }
                        out.push(Target { path: text, size, files, cloud: i.cloud, newest, dir, volatile, survivor });
                    }
                }
            };
            match cache {
                // 캐시 폴더 자체는 남기고 안의 항목만 보낸다.
                Some(age) => {
                    for e in fsx::list(&path).unwrap_or_default() {
                        if !e.link {
                            add(path.join(&e.name), true, None, age);
                        }
                    }
                }
                None if f.id == "modules" || f.id == "leftover" => add(path, false, None, 0),
                None => add(path, false, Some((i.size, i.changed)), 0),
            }
        }
        out
    }

    /// `plan`이 만든 목록만, 한 번만 보낸다.
    pub fn send(&self, token: u64) -> Result<Outcome, String> {
        if self.busy.swap(true, Relaxed) {
            return Err("이미 처리 중입니다.".into());
        }
        let _busy = Busy(self);
        let taken = self.plan.lock().unwrap().take();
        let (plan, _, root, total) = taken.filter(|(p, at, ..)| p.token == token && at.elapsed() < VALID)
            .ok_or("확인한 지 오래됐거나 목록이 바뀌었습니다. 다시 확인하십시오.")?;
        if plan.size > self.bin.room(&root, total) {
            return Err("휴지통에 담을 수 있는 용량을 넘습니다.".into());
        }
        self.cancel.store(false, Relaxed);
        let total = plan.parts.iter().map(|p| p.targets.len() as u64).sum();
        *self.work.lock().unwrap() = Work { running: true, total, ..Work::default() };

        // 중간에 꺼져도 무엇을 보냈는지 알 수 있게 먼저 적는다. 적을 수 없으면 보내지 않는다.
        let mut rec = Record {
            id: self.history.next_id(), at: now(), ended: 0, drive: root.to_string_lossy().into_owned(),
            items: plan.parts.iter().flat_map(|p| p.targets.iter().map(|t| Entry {
                path: t.path.clone(), size: t.size, files: t.files, title: p.title.clone(), state: State::Waiting,
            })).collect(),
        };
        self.history.save(&rec)?;

        let mut out = Outcome { size: 0, files: 0, skipped: vec![], cancelled: false, sent: vec![] };
        let mut last_save = Instant::now();
        let all: Vec<(&str, &Target)> = plan.parts.iter().flat_map(|p| p.targets.iter().map(move |t| (p.id.as_str(), t))).collect();
        for (n, (finding, t)) in all.into_iter().enumerate() {
            if self.cancel.load(Relaxed) {
                out.cancelled = true;
                break;
            }
            {
                let mut w = self.work.lock().unwrap();
                w.done = n as u64;
                w.path = t.path.clone();
            }
            let path = Path::new(&t.path);
            let r = self.recheck(t, &root).and_then(|()| self.bin.send(path));
            match r {
                Ok(()) => {
                    rec.items[n].state = State::Sent;
                    out.size += t.size;
                    out.files += t.files;
                    out.sent.push((finding.into(), t.path.clone(), t.size, t.files));
                }
                Err(why) => {
                    rec.items[n].state = State::Skipped;
                    out.skipped.push((t.path.clone(), why));
                }
            }
            if last_save.elapsed() > Duration::from_secs(2) {
                let _ = self.history.save(&rec);
                last_save = Instant::now();
            }
        }
        rec.items.retain(|i| i.state == State::Sent);
        rec.ended = now();
        self.history.save(&rec)?;
        Ok(out)
    }

    fn recheck(&self, t: &Target, root: &Path) -> Result<(), String> {
        let path = Path::new(&t.path);
        if let Some(why) = self.forbidden(path, root) {
            return Err(why.into());
        }
        if !t.volatile {
            let (size, files, newest, dir) = look(path)?;
            if (size, files, newest, dir) != (t.size, t.files, t.newest, t.dir) {
                return Err("확인한 뒤 바뀜".into());
            }
        } else if fsx::is_link(path) {
            return Err("다른 위치를 가리키는 링크".into());
        }
        match &t.survivor {
            Some(s) if !unchanged(s) => Err("남길 원본을 확인할 수 없음".into()),
            _ => Ok(()),
        }
    }

    pub fn work(&self) -> Work {
        self.work.lock().unwrap().clone()
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Relaxed);
    }

    /// 기록에, 지금 복원할 수 있는지를 더해 돌려준다.
    pub fn history(&self) -> Vec<Record> {
        let in_bin = Index::new(self.bin.list().unwrap_or_default());
        let mut all = self.history.load();
        for r in &mut all {
            let when = (r.at, r.ended);
            for i in &mut r.items {
                if matches!(i.state, State::Sent | State::Waiting) && in_bin.find(when, i).is_none() {
                    i.state = if i.state == State::Sent { State::Gone } else { State::Skipped };
                } else if i.state == State::Waiting {
                    i.state = State::Sent;
                }
            }
            r.items.retain(|i| i.state != State::Skipped);
        }
        all.retain(|r| !r.items.is_empty());
        all
    }

    /// 한 기록에서 고른 경로(없으면 전부)를 원래 자리로 되돌린다.
    pub fn restore(&self, id: u64, paths: Option<&[String]>) -> Result<Outcome, String> {
        if self.busy.swap(true, Relaxed) {
            return Err("이미 처리 중입니다.".into());
        }
        let _busy = Busy(self);
        let mut rec = self.history.load().into_iter().find(|r| r.id == id).ok_or("기록을 찾을 수 없습니다.")?;
        let in_bin = Index::new(self.bin.list()?);
        let mut out = Outcome { size: 0, files: 0, skipped: vec![], cancelled: false, sent: vec![] };
        self.cancel.store(false, Relaxed);
        *self.work.lock().unwrap() = Work { running: true, total: rec.items.len() as u64, ..Work::default() };
        for n in 0..rec.items.len() {
            let i = rec.items[n].clone();
            if paths.is_some_and(|p| !p.contains(&i.path)) || i.state == State::Restored {
                continue;
            }
            if self.cancel.load(Relaxed) {
                out.cancelled = true;
                break;
            }
            {
                let mut w = self.work.lock().unwrap();
                w.done = n as u64;
                w.path = i.path.clone();
            }
            match in_bin.find((rec.at, rec.ended), &i).ok_or("휴지통에 없음".to_string()).and_then(|b| self.bin.restore(b)) {
                Ok(()) => {
                    rec.items[n].state = State::Restored;
                    out.size += i.size;
                    out.files += i.files;
                }
                Err(why) => out.skipped.push((i.path, why)),
            }
        }
        self.history.save(&rec)?;
        Ok(out)
    }

    pub fn bin_used(&self, root: &Path) -> (u64, u64) {
        self.bin.used(root)
    }

    /// 휴지통을 비운다. 되돌릴 수 없다. 확인 화면에서 본 개수와 다르면 멈춘다.
    pub fn empty_bin(&self, root: &Path, seen: (u64, u64)) -> Result<(), String> {
        if self.busy.swap(true, Relaxed) {
            return Err("이미 처리 중입니다.".into());
        }
        let _busy = Busy(self);
        if self.bin.used(root) != seen {
            return Err("확인한 뒤 휴지통 내용이 바뀌었습니다. 다시 확인하십시오.".into());
        }
        self.bin.empty(root)
    }
}

fn unchanged((p, size, changed): &(PathBuf, u64, i64)) -> bool {
    look(p).is_ok_and(|(s, _, t, dir)| !dir && s == *size && near(t, *changed))
}

/// 원래 경로로 찾는 휴지통 목록.
struct Index(HashMap<String, Vec<bin::InBin>>);

impl Index {
    fn new(all: Vec<bin::InBin>) -> Index {
        let mut m: HashMap<String, Vec<bin::InBin>> = HashMap::new();
        for b in all {
            m.entry(b.original.to_string_lossy().to_lowercase()).or_default().push(b);
        }
        Index(m)
    }

    /// 이 앱이 그때 보낸 것만 찾는다. 같은 경로를 사용자가 따로 지운 것은 다루지 않는다.
    fn find(&self, (at, ended): (i64, i64), i: &Entry) -> Option<&bin::InBin> {
        let end = if ended == 0 { i64::MAX - 5 } else { ended };
        self.0.get(&i.path.to_lowercase())?.iter().find(|b| b.deleted_at >= at - 5 && b.deleted_at <= end + 5)
    }
}

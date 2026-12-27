//! 게임을 지켜보다가 버벅인 순간의 원인을 남긴다. 게임과 안티치트 프로세스는 열지 않고, Windows가 알려주는 값만 읽는다.

mod boost;
mod check;
mod frames;
mod judge;
#[cfg(windows)]
mod win;

pub use boost::hands_off;
pub use check::Check;
pub use frames::helper;
pub use judge::{explain, Cause, Finding, Session, Stutter};

use boost::{Boost, Os};
use frames::Frames;
use judge::{Recorder, Tick};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use undummy_core::perf::{self, game_name, App, Meter, Running, Sample};
use undummy_core::specs;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Polite {
    pub exe: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// 게임을 지켜본다.
    pub watch: bool,
    /// 게임 모드.
    pub boost: bool,
    pub power: bool,
    /// 게임에 양보하라고 사용자가 고른 프로그램.
    pub polite: Vec<Polite>,
    /// 게임이 아니라고 사용자가 알려준 프로그램.
    pub not_games: Vec<String>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { watch: false, boost: false, power: true, polite: vec![], not_games: vec![] }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    pub exe: String,
    pub name: String,
    pub secs: u32,
    pub fps: Option<f32>,
    pub stutters: usize,
    /// 가장 많은 원인. 아직 없으면 None.
    pub top: Option<String>,
    pub power: bool,
    pub polite: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Played {
    #[serde(flatten)]
    pub session: Session,
    pub findings: Vec<Finding>,
    /// 이름을 아는 게임. 아니면 화면에서 '게임이 아님'으로 바꿀 수 있다.
    pub known: bool,
}

impl Played {
    fn new(session: Session) -> Played {
        Played { findings: explain(&session), known: game_name(&session.exe).is_some(), session }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub settings: Settings,
    pub live: Option<Live>,
    pub frames: frames::State,
    pub frames_error: Option<String>,
    pub played: Vec<Played>,
}

pub enum Event {
    Started,
    /// 너무 짧아 기록하지 않은 게임은 None.
    Ended(Option<Played>),
}

struct Shared {
    settings: Mutex<Settings>,
    live: Mutex<Option<Live>>,
    sessions: Mutex<Vec<Session>>,
    frames: Frames,
    stop: AtomicBool,
    data: PathBuf,
}

pub struct Watcher {
    shared: Arc<Shared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

const KEEP: usize = 30;
/// 이보다 짧은 게임은 기록하지 않는다.
const SHORTEST: u32 = 60;

fn load<T: serde::de::DeserializeOwned + Default>(p: &Path) -> T {
    std::fs::read(p).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// 쓰다가 꺼져도 이전 내용이 남도록 새 파일에 쓰고 이름을 바꾼다.
fn save<T: Serialize>(p: &Path, v: &T) {
    let tmp = p.with_extension("tmp");
    if serde_json::to_vec(v).is_ok_and(|b| std::fs::write(&tmp, b).is_ok()) {
        let _ = std::fs::rename(tmp, p);
    }
}

impl Watcher {
    pub fn new(data: &Path, tell: impl Fn(Event) + Send + 'static) -> Watcher {
        let _ = std::fs::create_dir_all(data);
        let shared = Arc::new(Shared {
            settings: Mutex::new(load(&data.join("game.json"))), live: Mutex::default(), sessions: Mutex::new(load(&data.join("games.json"))),
            frames: Frames::default(), stop: AtomicBool::new(false), data: data.into(),
        });
        let s = shared.clone();
        let thread = std::thread::spawn(move || watch(&s, tell));
        Watcher { shared, thread: Mutex::new(Some(thread)) }
    }

    pub fn settings(&self) -> Settings {
        self.shared.settings.lock().unwrap().clone()
    }

    pub fn set(&self, mut s: Settings) {
        s.polite.retain(|p| !hands_off(&p.exe));
        if !s.watch {
            self.shared.frames.off();
        }
        save(&self.shared.data.join("game.json"), &s);
        *self.shared.settings.lock().unwrap() = s;
    }

    /// 켜면 Windows 권한 창이 한 번 뜬다. 앱을 끄면 함께 꺼진다.
    pub fn frames(&self, on: bool) {
        if on { self.shared.frames.on() } else { self.shared.frames.off() }
    }

    pub fn status(&self) -> Status {
        let (frames, frames_error) = self.shared.frames.state();
        let played = self.shared.sessions.lock().unwrap().iter().rev().cloned().map(Played::new).collect();
        Status { settings: self.settings(), live: self.shared.live.lock().unwrap().clone(), frames, frames_error, played }
    }

    /// 게임 기록만 지운다. 이 앱이 만든 파일이다.
    pub fn forget(&self) {
        let mut s = self.shared.sessions.lock().unwrap();
        s.clear();
        save(&self.shared.data.join("games.json"), &*s);
    }

    pub fn checks(&self) -> Vec<Check> {
        let tarkov = self.shared.sessions.lock().unwrap().iter().any(|s| s.exe.starts_with("escapefromtarkov"));
        check::run(tarkov)
    }

    /// 앱을 끌 때 부른다. 바꿔 둔 설정을 되돌릴 때까지 기다린다.
    pub fn close(&self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.frames.off();
        if let Some(t) = self.thread.lock().unwrap().take() {
            let _ = t.join();
        }
    }
}

/// 전체 화면이어도 게임이 아닌 프로그램.
fn not_game(exe: &str, s: &Settings) -> bool {
    const NAMES: [&str; 26] = ["chrome.exe", "msedge.exe", "whale.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe", "explorer.exe", "undummy.exe", "steam.exe",
        "steamwebhelper.exe", "discord.exe", "vlc.exe", "potplayermini64.exe", "potplayermini.exe", "kmplayer64.exe", "powerpnt.exe", "obs64.exe", "applicationframehost.exe",
        "shellexperiencehost.exe", "searchhost.exe", "lockapp.exe", "photos.exe", "mpc-hc64.exe", "bsglauncher.exe", "epicgameslauncher.exe"];
    NAMES.contains(&exe) || s.not_games.iter().any(|n| n == exe)
}

/// 맨 앞 프로그램이 게임인지. 모르는 이름이면 전체 화면이면서 그래픽카드를 쓰고 있어야 한다.
fn is_game(exe: &str, full: bool, gpu: Option<f32>, s: &Settings) -> bool {
    !not_game(exe, s) && (game_name(exe).is_some() || full && gpu.is_some_and(|g| g >= 20.0))
}

fn pause(s: &Shared, d: Duration) {
    let end = Instant::now() + d;
    while !s.stop.load(Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(windows)]
use win::{foreground, Windows as System};
#[cfg(not(windows))]
fn foreground() -> Option<(u32, bool)> { None }
#[cfg(not(windows))]
struct System;
#[cfg(not(windows))]
impl Os for System {
    fn plan(&self) -> Option<u128> { None }
    fn set_plan(&self, _: u128) -> bool { false }
    fn lower(&self, _: &Running, _: bool) -> Option<u32> { None }
    fn raise(&self, _: u32, _: i64, _: u32) {}
    fn keeps_plan(&self) -> bool { false }
}

fn watch(s: &Shared, tell: impl Fn(Event)) {
    let os: Box<dyn Os> = Box::new(System);
    let mut boost = Boost::new(os, s.data.join("boost.json"));
    while !s.stop.load(Relaxed) {
        pause(s, Duration::from_secs(3));
        let set = s.settings.lock().unwrap().clone();
        if !set.watch {
            continue;
        }
        let Some((pid, full)) = foreground() else { continue };
        let Some(game) = perf::running().into_iter().find(|r| r.pid == pid) else { continue };
        if not_game(&game.exe, &set) || !full && game_name(&game.exe).is_none() {
            continue;
        }
        let mut meter = Meter::for_game();
        meter.read();
        if game_name(&game.exe).is_none() {
            pause(s, Duration::from_secs(2));
            let gpu = meter.read().and_then(|x| x.apps.into_iter().find(|a| a.exe == game.exe)).map(|a| a.gpu);
            if !is_game(&game.exe, full, gpu, &set) {
                continue;
            }
        }
        tell(Event::Started);
        let done = play(s, &game, &mut meter, &mut boost);
        // 마지막 몇 초 사이에 새로 뜬 프로그램까지 찾아서 되돌린다.
        let set = s.settings.lock().unwrap().clone();
        if set.boost {
            boost.apply(&set, &game.exe, &perf::running());
        }
        boost.revert();
        *s.live.lock().unwrap() = None;
        let played = done.filter(|d| d.secs >= SHORTEST).map(|d| {
            let mut all = s.sessions.lock().unwrap();
            all.push(d.clone());
            let extra = all.len().saturating_sub(KEEP);
            all.drain(..extra);
            save(&s.data.join("games.json"), &*all);
            Played::new(d)
        });
        tell(Event::Ended(played));
    }
}

/// 게임이 끝나거나 지켜보기를 끌 때까지 1초마다 잰다.
fn play(s: &Shared, game: &Running, meter: &mut Meter, boost: &mut Boost) -> Option<Session> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?;
    let mut r = Recorder::new(Session { id: now.as_millis() as u64, exe: game.exe.clone(), name: game_name(&game.exe).unwrap_or(&game.exe).to_string(), at: now.as_secs() as i64, ..Session::default() });
    let vram = specs::largest_video_memory();
    let (begin, mut n) = (Instant::now(), 0u32);
    let mut temp = None;
    loop {
        pause(s, Duration::from_secs(1).saturating_sub(begin.elapsed().saturating_sub(Duration::from_secs(u64::from(n)))));
        n = begin.elapsed().as_secs() as u32;
        let set = s.settings.lock().unwrap().clone();
        if s.stop.load(Relaxed) || !set.watch || set.not_games.contains(&game.exe) {
            break;
        }
        if n.is_multiple_of(5) {
            let list = perf::running();
            if !list.iter().any(|p| (p.pid, p.created) == (game.pid, game.created)) {
                break;
            }
            if set.boost {
                boost.apply(&set, &game.exe, &list);
                r.session.boosted = true;
            } else {
                boost.revert();
            }
            temp = perf::gpu_temp();
        }
        let Some(x) = meter.read() else { continue };
        if let Some(a) = x.apps.iter().find(|a| a.exe == game.exe) {
            r.session.name = a.name.clone();
        }
        let front = foreground().is_some_and(|f| f.0 == game.pid);
        r.push(tick(x, &game.exe, r.session.secs.max(n), front, temp, s.frames.take(game.pid)), vram);
        let (power, polite) = boost.active();
        *s.live.lock().unwrap() = Some(Live {
            exe: game.exe.clone(), name: r.session.name.clone(), secs: n, fps: r.now_fps(), stutters: r.session.stutters.len(),
            top: explain(&r.session).into_iter().next().map(|f| f.title), power,
            polite: polite.into_iter().map(|e| set.polite.iter().find(|p| p.exe == e).map_or(e, |p| p.name.clone())).collect(),
        });
    }
    Some(r.finish())
}

fn tick(x: Sample, game: &str, t: u32, front: bool, temp: Option<u32>, frames: Vec<(f32, f32)>) -> Tick {
    let game_io = x.apps.iter().find(|a| a.exe == game).map_or(0, |a| a.io);
    // 화면 표시는 게임 화면을 내보내는 일이라 게임이 멈추면 같이 튄다. 원인으로 세지 않는다.
    let mut others: Vec<App> = x.apps.into_iter().filter(|a| ![game, "undummy.exe", "Windows 화면 표시"].contains(&a.exe.as_str()) && (a.cpu >= 0.5 || a.io >= 1_000_000)).collect();
    others.iter_mut().filter(|a| boost::anticheat(&a.exe)).for_each(|a| a.system = true);
    others.sort_by(|a, b| b.cpu.total_cmp(&a.cpu));
    Tick { t, front, cpu: x.cpu, gpu: x.gpu, disk: x.disk, mem: x.mem, paging: x.paging, vram: x.vram, clock: x.clock, temp, others, game_io, frames }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_games_from_other_full_screen_programs() {
        let s = Settings { not_games: vec!["kiosk.exe".into()], ..Settings::default() };
        assert!(is_game("escapefromtarkov.exe", false, None, &s));
        assert!(is_game("newgame.exe", true, Some(60.0), &s));
        assert!(!is_game("newgame.exe", false, Some(60.0), &s) && !is_game("newgame.exe", true, Some(3.0), &s));
        assert!(!is_game("chrome.exe", true, Some(60.0), &s) && !is_game("kiosk.exe", true, Some(60.0), &s));
    }

    #[test]
    fn settings_and_history_survive_a_restart() {
        let d = tempfile::tempdir().unwrap();
        let w = Watcher::new(d.path(), |_| {});
        assert_eq!(w.settings(), Settings::default());
        let polite = |e: &str| Polite { exe: e.into(), name: e.into() };
        w.set(Settings { boost: true, polite: vec![polite("chrome.exe"), polite("beservice_x64.exe")], ..Settings::default() });
        w.close();
        let w = Watcher::new(d.path(), |_| {});
        assert!(w.settings().boost && w.settings().polite == [polite("chrome.exe")]);
        assert!(w.status().played.is_empty());
        w.close();
    }

    /// 게임과 다른 프로그램의 메모리를 읽거나, 코드를 넣거나, 끄는 호출이 들어오면 실패한다.
    #[test]
    fn never_reaches_into_other_programs() {
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
            let p = f.unwrap().path();
            let s = std::fs::read_to_string(&p).unwrap();
            let s = s.split("mod tests {").next().unwrap();
            for b in ["ReadProcessMemory", "WriteProcessMemory", "VirtualAllocEx", "CreateRemoteThread", "SetWindowsHook", "TerminateProcess", "SuspendThread",
                "PROCESS_VM_", "PROCESS_ALL_ACCESS", "PROCESS_TERMINATE", "taskkill", "DebugActiveProcess", "SendInput"] {
                assert!(!s.contains(b), "{}: {b}", p.display());
            }
        }
    }
}

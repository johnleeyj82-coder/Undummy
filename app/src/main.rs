#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use base64::Engine;
use serde::Serialize;
use std::path::{Component, Path};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_notification::NotificationExt;
use undummy_clean::{Cleaner, Outcome, Pick, Plan, Record, SystemBin, Work};
use undummy_core::perf::{self, Facts, Health, Monitor};
use undummy_core::startup::{self, Startup};
use undummy_core::{env, model::*, specs, Scanner};
use undummy_find::{Finder, Found, Settings, Status};
use undummy_game::{self as game, Event, Watcher};

type Res<T> = Result<T, String>;

/// 오래 걸리는 일은 화면이 멈추지 않게 다른 스레드에서 한다.
async fn blocking<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppHandle) -> T + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(move || f(&app)).await.map_err(|_| "작업을 완료하지 못했습니다.".into())
}

#[tauri::command]
async fn drives(s: State<'_, Scanner>) -> Result<Vec<Drive>, ()> {
    Ok(env::drives(s.env()))
}

/// 목록에 있는 드라이브만 스캔한다.
#[tauri::command]
async fn start(s: State<'_, Scanner>, root: String) -> Res<bool> {
    let drive = env::drives(s.env()).into_iter().find(|d| d.root == root).ok_or("드라이브를 찾을 수 없습니다.")?;
    Ok(s.start(drive))
}

#[tauri::command]
fn progress(s: State<Scanner>) -> Progress {
    s.progress()
}

#[tauri::command]
fn cancel(s: State<Scanner>) {
    s.cancel()
}

#[tauri::command]
fn skip_compare(s: State<Scanner>) {
    s.skip_compare()
}

#[tauri::command]
async fn report(s: State<'_, Scanner>) -> Result<Option<Report>, ()> {
    Ok(s.report())
}

#[tauri::command]
async fn children(s: State<'_, Scanner>, path: String) -> Result<Option<DirView>, ()> {
    Ok(s.children(&path))
}

#[tauri::command]
async fn computer() -> Vec<specs::Spec> {
    specs::read()
}

/// 탐색기에서 위치만 보여 준다. 파일을 실행하지 않는다.
fn reveal(p: &Path) -> Res<()> {
    let text = p.to_string_lossy();
    if text.contains('"') || !p.is_absolute() || p.components().any(|c| c == Component::ParentDir) {
        return Err("열 수 없는 위치입니다.".into());
    }
    if !p.exists() {
        return Err("파일이 이미 옮겨졌거나 삭제되었습니다.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{text}\"")).spawn().map_err(|_| "탐색기를 열 수 없습니다.")?;
    }
    Ok(())
}

#[tauri::command]
async fn show(s: State<'_, Scanner>, path: String) -> Res<()> {
    let root = s.report().ok_or("스캔 결과가 없습니다.")?.drive.root;
    if !Path::new(&path).starts_with(&root) {
        return Err("열 수 없는 위치입니다.".into());
    }
    reveal(Path::new(&path))
}

// 삭제와 복원

/// 보낼 목록을 만들 뿐 아무것도 옮기지 않는다.
#[tauri::command]
async fn plan(app: AppHandle, picks: Vec<Pick>) -> Res<Plan> {
    blocking(app, move |a| {
        let r = a.state::<Scanner>().report().ok_or("스캔 결과가 없습니다.")?;
        a.state::<Cleaner>().plan(&r, &picks)
    }).await?
}

/// 확인 화면에서 승인한 목록만 휴지통으로 보낸다.
#[tauri::command]
async fn send(app: AppHandle, token: u64) -> Res<Outcome> {
    blocking(app, move |a| {
        let out = a.state::<Cleaner>().send(token)?;
        a.state::<Scanner>().sent(&out.sent);
        a.state::<Scanner>().refresh();
        Ok(out)
    }).await?
}

#[tauri::command]
fn work(c: State<Cleaner>) -> Work {
    c.work()
}

#[tauri::command]
fn stop_work(c: State<Cleaner>) {
    c.cancel()
}

#[tauri::command]
async fn history(app: AppHandle) -> Res<Vec<Record>> {
    blocking(app, |a| a.state::<Cleaner>().history()).await
}

#[tauri::command]
async fn restore(app: AppHandle, id: u64, paths: Option<Vec<String>>) -> Res<Outcome> {
    blocking(app, move |a| {
        let r = a.state::<Cleaner>().restore(id, paths.as_deref());
        a.state::<Scanner>().refresh();
        r
    }).await?
}

#[derive(Serialize)]
struct BinInfo {
    root: String,
    size: u64,
    count: u64,
}

#[tauri::command]
async fn bins(app: AppHandle) -> Res<Vec<BinInfo>> {
    blocking(app, |a| {
        env::drives(a.state::<Scanner>().env()).into_iter().map(|d| {
            let (size, count) = a.state::<Cleaner>().bin_used(Path::new(&d.root));
            BinInfo { root: d.root, size, count }
        }).filter(|b| b.count > 0).collect()
    }).await
}

/// 되돌릴 수 없는 유일한 동작. 화면에서 본 크기와 개수를 같이 받아 달라졌으면 멈춘다.
#[tauri::command]
async fn empty_bin(app: AppHandle, root: String, size: u64, count: u64) -> Res<()> {
    blocking(app, move |a| {
        let s = a.state::<Scanner>();
        if !env::drives(s.env()).iter().any(|d| d.root == root) {
            return Err("드라이브를 찾을 수 없습니다.".to_string());
        }
        let r = a.state::<Cleaner>().empty_bin(Path::new(&root), (size, count));
        s.refresh();
        r
    }).await?
}

// 상태 진단

/// 자주 바뀌지 않는 값은 1분에 한 번만 읽는다.
#[derive(Default)]
struct Slow(Mutex<Option<(Instant, Facts, Vec<Startup>)>>);

impl Slow {
    fn get(&self, s: &Scanner) -> (Facts, Vec<Startup>) {
        let mut c = self.0.lock().unwrap();
        if c.as_ref().is_none_or(|(at, ..)| at.elapsed() > Duration::from_secs(60)) {
            let list = startup::list();
            let space = env::drives(s.env()).into_iter().find(|d| d.system).map(|d| (d.free, d.total));
            let facts = Facts { space, startups: list.iter().filter(|x| x.on).count(), ..Facts::default() };
            *c = Some((Instant::now(), facts, list));
        }
        let (_, f, l) = c.as_ref().unwrap();
        (f.clone(), l.clone())
    }
}

/// `full`이면 상태 진단 화면이 열려 있다. 그때만 그래픽카드 온도를 읽는다.
#[tauri::command]
async fn health(app: AppHandle, full: bool) -> Res<Health> {
    blocking(app, move |a| {
        let (mut f, _) = a.state::<Slow>().get(&a.state::<Scanner>());
        f.gpu_temp = if full { perf::gpu_temp() } else { None };
        a.state::<Monitor>().health(f)
    }).await
}

#[tauri::command]
async fn startups(app: AppHandle) -> Res<Vec<Startup>> {
    blocking(app, |a| a.state::<Slow>().get(&a.state::<Scanner>()).1).await
}

/// 끄는 일은 Windows 화면에서 사용자가 직접 한다.
#[tauri::command]
fn open_windows(what: &str) -> Res<()> {
    let target = match what {
        "startup" => "ms-settings:startupapps",
        "tasks" => r"C:\Windows\System32\Taskmgr.exe",
        "gamemode" => "ms-settings:gaming-gamemode",
        "captures" => "ms-settings:gaming-gamedvr",
        "display" => "ms-settings:display-advanced",
        "memory" => r"C:\Windows\System32\SystemPropertiesPerformance.exe",
        "power" => r"C:\Windows\System32\powercfg.cpl",
        _ => return Err("열 수 없는 화면입니다.".into()),
    };
    if cfg!(windows) {
        std::process::Command::new("explorer.exe").arg(target).spawn().map_err(|_| "Windows 화면을 열 수 없습니다.")?;
    }
    Ok(())
}

// 파일 찾기

#[tauri::command]
fn find_status(f: State<Finder>) -> Status {
    f.status()
}

#[tauri::command]
fn find_start(f: State<Finder>, settings: Settings) -> bool {
    f.start(settings)
}

#[tauri::command]
fn find_stop(f: State<Finder>) {
    f.stop()
}

#[tauri::command]
async fn find_forget(app: AppHandle) -> Res<()> {
    blocking(app, |a| a.state::<Finder>().forget()).await?
}

#[tauri::command]
async fn find_search(app: AppHandle, text: String, off: Vec<String>) -> Res<Found> {
    blocking(app, move |a| a.state::<Finder>().search(&text, &off)).await?
}

#[derive(Serialize)]
struct Preview {
    text: Option<String>,
    image: Option<String>,
}

#[tauri::command]
async fn find_preview(app: AppHandle, id: i64) -> Res<Preview> {
    blocking(app, move |a| {
        let f = a.state::<Finder>();
        let image = f.thumbnail(id, 480).map(|b| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b)));
        Preview { text: f.preview(id), image }
    }).await
}

#[tauri::command]
async fn find_show(app: AppHandle, id: i64) -> Res<()> {
    blocking(app, move |a| reveal(&a.state::<Finder>().path(id).ok_or("색인에 없는 파일입니다.")?)).await?
}

/// 폴더 선택 창에서 사용자가 고른 폴더. 취소하면 None.
#[tauri::command]
async fn pick_folder(app: AppHandle) -> Res<Option<String>> {
    blocking(app, |a| a.dialog().file().blocking_pick_folder().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())).await
}

// 게임

#[tauri::command]
async fn game_status(app: AppHandle) -> Res<game::Status> {
    blocking(app, |a| a.state::<Watcher>().status()).await
}

#[tauri::command]
async fn game_set(app: AppHandle, settings: game::Settings) -> Res<()> {
    let watch = settings.watch;
    blocking(app.clone(), move |a| a.state::<Watcher>().set(settings)).await?;
    tray(&app).set_visible(watch).map_err(|_| "알림 영역 아이콘을 바꾸지 못했습니다.".into())
}

/// 켜면 Windows 권한 창이 뜬다.
#[tauri::command]
fn game_frames(w: State<Watcher>, on: bool) {
    w.frames(on)
}

#[tauri::command]
async fn game_checks(app: AppHandle) -> Res<Vec<game::Check>> {
    blocking(app, |a| a.state::<Watcher>().checks()).await
}

#[tauri::command]
async fn game_forget(app: AppHandle) -> Res<()> {
    blocking(app, |a| a.state::<Watcher>().forget()).await
}

/// 게임에 양보하게 할 수 있는 프로그램. 지금 켜져 있는 것과 이미 고른 것.
#[tauri::command]
async fn game_programs(app: AppHandle) -> Res<Vec<game::Polite>> {
    blocking(app, |a| {
        let mut v = a.state::<Watcher>().settings().polite;
        let mut now = a.state::<Monitor>().health(Facts::default()).apps;
        now.sort_by_key(|p| std::cmp::Reverse(p.mem));
        for p in now.into_iter().filter(|p| !p.system && !game::hands_off(&p.exe)) {
            if !v.iter().any(|x| x.exe == p.exe) {
                v.push(game::Polite { exe: p.exe, name: p.name });
            }
        }
        v
    }).await
}

/// 게임하는 동안 이 앱의 색인 작업을 멈췄다가 이어서 한다.
fn on_game(app: &AppHandle, e: Event, paused: &Mutex<Option<Settings>>) {
    let Some(f) = app.try_state::<Finder>() else { return };
    match e {
        Event::Started => {
            let s = f.status();
            if s.running {
                f.stop();
                *paused.lock().unwrap() = Some(s.settings);
            }
        }
        Event::Ended(played) => {
            if let Some(s) = paused.lock().unwrap().take() {
                f.start(s);
            }
            let Some(p) = played else { return };
            let (n, about) = (p.session.stutters.len(), if p.session.measured { "" } else { "약 " });
            let text = match p.findings.first() {
                None => "버벅임이 없었습니다.".to_string(),
                Some(f) => format!("버벅임 {about}{n}번. 가장 많은 원인: {}", f.title),
            };
            let _ = app.notification().builder().title(format!("{} 종료", p.session.name)).body(text).show();
        }
    }
}

struct Tray(TrayIcon);
fn tray(app: &AppHandle) -> TrayIcon {
    app.state::<Tray>().0.clone()
}

fn open(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn main() {
    if game::helper() {
        return;
    }
    tauri::Builder::default()
        // 창을 숨긴 채 다시 실행하면 새로 켜지 않고 그 창을 보여 준다.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| open(app)))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let env = env::Env::detect();
            let data = app.path().app_local_data_dir()?;
            app.manage(Cleaner::new(env.clone(), Box::new(SystemBin), &data));
            app.manage(Finder::new(env.clone(), &data));
            app.manage(Scanner::new(env));
            app.manage(Monitor::new());
            app.manage(Slow::default());
            let (handle, paused) = (app.handle().clone(), Mutex::new(None));
            let w = Watcher::new(&data, move |e| on_game(&handle, e, &paused));
            let menu = Menu::with_items(app, &[&MenuItem::with_id(app, "open", "Undummy 열기", true, None::<&str>)?, &MenuItem::with_id(app, "quit", "끄기", true, None::<&str>)?])?;
            let mut t = TrayIconBuilder::new().tooltip("Undummy: 게임 버벅임 기록 중").menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(|app, e| if e.id() == "quit" { app.exit(0) } else { open(app) })
                .on_tray_icon_event(|t, e| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                        open(t.app_handle());
                    }
                });
            if let Some(i) = app.default_window_icon() {
                t = t.icon(i.clone());
            }
            let t = t.build(app)?;
            t.set_visible(w.settings().watch)?;
            app.manage(Tray(t));
            app.manage(w);
            Ok(())
        })
        // 게임을 지켜보는 동안 창을 닫으면 숨기기만 한다. 완전히 끄는 것은 알림 영역 아이콘에서 한다.
        .on_window_event(|w, e| {
            if let WindowEvent::CloseRequested { api, .. } = e {
                if w.state::<Watcher>().settings().watch && w.hide().is_ok() {
                    api.prevent_close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            drives, start, progress, cancel, skip_compare, report, children, computer, show, plan, send, work, stop_work, history, restore, bins, empty_bin,
            health, startups, open_windows, find_status, find_start, find_stop, find_forget, find_search, find_preview, find_show, pick_folder,
            game_status, game_set, game_frames, game_checks, game_forget, game_programs
        ])
        .build(tauri::generate_context!())
        .expect("Undummy를 시작할 수 없습니다.")
        .run(|app, e| {
            if let RunEvent::Exit = e {
                app.state::<Watcher>().close();
            }
        });
}

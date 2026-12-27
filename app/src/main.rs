#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use tauri::State;
use undummy_core::{env, model::*, specs, Scanner};

#[tauri::command]
async fn drives(s: State<'_, Scanner>) -> Result<Vec<Drive>, ()> {
    Ok(env::drives(s.env()))
}

/// 목록에 있는 드라이브만 스캔한다.
#[tauri::command]
async fn start(s: State<'_, Scanner>, root: String) -> Result<bool, String> {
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
#[tauri::command]
async fn show(s: State<'_, Scanner>, path: String) -> Result<(), String> {
    let p = std::path::Path::new(&path);
    let root = s.report().ok_or("스캔 결과가 없습니다.")?.drive.root;
    if path.contains('"') || !p.starts_with(&root) || p.components().any(|c| c == std::path::Component::ParentDir) {
        return Err("열 수 없는 위치입니다.".into());
    }
    if !p.exists() {
        return Err("파일이 이미 옮겨졌거나 삭제되었습니다.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{path}\"")).spawn().map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .manage(Scanner::new(env::Env::detect()))
        .invoke_handler(tauri::generate_handler![drives, start, progress, cancel, skip_compare, report, children, computer, show])
        .run(tauri::generate_context!())
        .expect("Undummy를 시작할 수 없습니다.");
}

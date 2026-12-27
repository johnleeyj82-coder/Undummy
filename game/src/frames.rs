//! 프레임 시간. Windows가 남기는 화면 출력 기록(ETW)을 PresentMon으로 읽는다. 게임 프로세스에는 접근하지 않는다.
//! 기록을 읽으려면 관리자 권한이 필요해서, 이 앱을 `--watch` 인자로 한 번 더 실행한 도우미만 권한을 받는다.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// 함께 설치하는 PresentMon 2.3.1. 파일이 바뀌었으면 관리자 권한으로 실행하지 않는다.
#[cfg_attr(not(windows), allow(dead_code))]
const PRESENTMON: &str = "PresentMon.exe";
#[cfg_attr(not(windows), allow(dead_code))]
const HASH: &str = "b9ed5f4b3d19340d44e976f710110bd7bfbb892353293cb491f5df9f364ec5b2";
#[cfg_attr(not(windows), allow(dead_code))]
const PIPE: &str = r"\\.\pipe\undummy-frames-";

/// PresentMon CSV의 열 위치.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns { n: usize, pid: usize, ms: usize, gpu: Option<usize> }

impl Columns {
    fn read(line: &str) -> Option<Columns> {
        let v: Vec<&str> = line.trim().trim_start_matches('\u{feff}').split(',').collect();
        let at = |n: &str| v.iter().position(|c| c.eq_ignore_ascii_case(n));
        Some(Columns { n: v.len(), pid: at("ProcessID")?, ms: at("msBetweenPresents")?, gpu: at("msGPUActive") })
    }

    fn frame(&self, line: &str) -> Option<(u32, f32, f32)> {
        let v: Vec<&str> = line.trim().split(',').collect();
        // 이름에 쉼표가 든 프로그램은 왼쪽 열이 밀리므로 오른쪽에서 센다.
        let shift = v.len().checked_sub(self.n)?;
        let ms: f32 = v[self.ms + shift].parse().ok()?;
        let gpu = self.gpu.and_then(|g| v[g + shift].parse().ok()).unwrap_or(0.0);
        (ms.is_finite() && ms > 0.0).then_some((v[self.pid + shift].parse().ok()?, ms, gpu))
    }
}

#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Inbox {
    want: u32,
    /// 켤 때마다 1씩 는다. 이전 연결의 스레드는 값이 다르면 끝난다.
    turn: u64,
    state: State,
    error: Option<String>,
    got: HashMap<u32, Vec<(f32, f32)>>,
    stop: Option<Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State { #[default] Off, Asking, On }

#[derive(Clone, Default)]
pub struct Frames(Arc<Mutex<Inbox>>);

impl Frames {
    pub fn state(&self) -> (State, Option<String>) {
        let i = self.0.lock().unwrap();
        (i.state, i.error.clone())
    }

    /// 모아 둔 프레임을 가져온다. 게임이 아닌 프로그램의 프레임은 버린다.
    pub fn take(&self, pid: u32) -> Vec<(f32, f32)> {
        let mut i = self.0.lock().unwrap();
        i.want = pid;
        let v = i.got.remove(&pid).unwrap_or_default();
        i.got.clear();
        v
    }

    pub fn off(&self) {
        let mut i = self.0.lock().unwrap();
        if let Some(s) = i.stop.take() {
            s.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        (i.state, i.turn) = (State::Off, i.turn + 1);
        i.got.clear();
    }

    #[cfg(not(windows))]
    pub fn on(&self) {
        self.0.lock().unwrap().error = Some("Windows에서만 잴 수 있습니다.".into());
    }
    #[cfg(windows)]
    pub fn on(&self) {
        win::on(self)
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn line(&self, cols: &mut Option<Columns>, line: &str) {
        match cols {
            None => *cols = Columns::read(line),
            Some(c) => if let Some((pid, ms, gpu)) = c.frame(line) {
                let mut i = self.0.lock().unwrap();
                if i.want == pid {
                    let v = i.got.entry(pid).or_default();
                    if v.len() < 20_000 {
                        v.push((ms, gpu));
                    }
                }
            }
        }
    }
}

/// 도우미로 실행됐으면 일을 마치고 true. 앱 창을 띄우지 않는다.
pub fn helper() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("--watch") {
        return false;
    }
    #[cfg(windows)]
    if let Some(p) = args.next().filter(|p| p.starts_with(PIPE)) {
        win::serve(&p);
    }
    true
}

#[cfg(windows)]
mod win {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::FromRawHandle;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_SHARE_READ, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION};
    use windows_sys::Win32::System::Pipes::*;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;

    const NO_WINDOW: u32 = 0x0800_0000;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn on(f: &Frames) {
        let (turn, stop) = {
            let mut i = f.0.lock().unwrap();
            if i.state != State::Off {
                return;
            }
            let stop = Arc::new(AtomicBool::new(false));
            (i.state, i.error, i.turn, i.stop) = (State::Asking, None, i.turn + 1, Some(stop.clone()));
            (i.turn, stop)
        };
        let f = f.clone();
        std::thread::spawn(move || {
            let error = listen(&f, turn, &stop).err();
            let mut i = f.0.lock().unwrap();
            if i.turn == turn {
                (i.state, i.error) = (State::Off, error);
            }
        });
    }

    fn listen(f: &Frames, turn: u64, stop: &AtomicBool) -> Result<(), String> {
        let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let name = format!("{PIPE}{}-{id:x}", std::process::id());
        let failed = |step: &str| format!("프레임 측정을 시작하지 못했습니다. ({step} {})", std::io::Error::last_os_error().raw_os_error().unwrap_or(0));
        // 읽기만 하지만, 연결된 뒤 기다리는 방식으로 바꾸려면 쓰기 권한도 있어야 한다.
        // SAFETY: 널로 끝나는 이름과 유효한 인자만 넘긴다. 핸들은 File이 닫는다.
        let pipe = unsafe {
            let h = CreateNamedPipeW(wide(&name).as_ptr(), PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 1 << 20, 0, std::ptr::null());
            if h == INVALID_HANDLE_VALUE {
                return Err(failed("파이프"));
            }
            (File::from_raw_handle(h), h)
        };
        let me = std::env::current_exe().map_err(|_| failed("위치"))?;
        // SAFETY: 널로 끝나는 문자열만 넘긴다. 여기서 Windows 권한 창이 뜬다.
        let r = unsafe { ShellExecuteW(std::ptr::null_mut(), wide("runas").as_ptr(), wide(&me.to_string_lossy()).as_ptr(), wide(&format!("--watch {name}")).as_ptr(), std::ptr::null(), 0) };
        if r as usize <= 32 {
            return Err("권한을 받지 못해 프레임은 재지 않습니다. 다른 측정은 그대로 됩니다.".into());
        }
        let begin = Instant::now();
        // SAFETY: 위에서 만든 파이프 핸들이다.
        while unsafe { ConnectNamedPipe(pipe.1, std::ptr::null_mut()) } == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
            if stop.load(Relaxed) || begin.elapsed() > Duration::from_secs(30) {
                return Err(failed("연결"));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let wait = PIPE_WAIT;
        // SAFETY: 같은 핸들의 읽기 방식만 바꾼다.
        if unsafe { SetNamedPipeHandleState(pipe.1, &wait, std::ptr::null(), std::ptr::null()) } == 0 {
            return Err(failed("설정"));
        }
        let (mut cols, mut raw) = (None, vec![]);
        let mut r = BufReader::new(pipe.0);
        // 도우미가 1초마다 빈 줄을 보내므로 멈추라는 신호를 늦지 않게 본다.
        while !stop.load(Relaxed) {
            raw.clear();
            if !matches!(r.by_ref().take(4096).read_until(b'\n', &mut raw), Ok(n) if n > 0) {
                return Err("프레임 측정이 중간에 끝났습니다.".into());
            }
            let line = String::from_utf8_lossy(&raw);
            if let Some(e) = line.strip_prefix('!') {
                return Err(e.trim().into());
            }
            f.line(&mut cols, &line);
            // 표는 화면에 무언가 그려질 때부터 온다. 그 전에 오는 빈 줄은 측정이 켜졌다는 뜻이다.
            {
                let mut i = f.0.lock().unwrap();
                if i.turn == turn && i.state == State::Asking {
                    i.state = State::On;
                }
            }
        }
        Ok(())
    }

    /// 관리자 권한으로 도는 쪽. 받은 이름의 파이프에 쓰기만 하고 명령은 받지 않는다.
    pub fn serve(name: &str) {
        let Ok(pipe) = OpenOptions::new().write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(name) else { return };
        let pipe = Arc::new(Mutex::new(pipe));
        if let Err(e) = relay(&pipe) {
            let _ = pipe.lock().unwrap().write_all(format!("!{e}\n").as_bytes());
        }
    }

    fn relay(pipe: &Arc<Mutex<File>>) -> Result<(), &'static str> {
        let exe = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join(PRESENTMON))).ok_or("설치 폴더를 찾지 못했습니다.")?;
        // 검사한 파일을 그대로 실행하도록, 끝날 때까지 다른 프로그램이 바꾸지 못하게 열어 둔다.
        let mut held = OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&exe).map_err(|_| "프레임 측정 파일이 없습니다. 앱을 다시 설치하십시오.")?;
        let mut b = vec![];
        held.read_to_end(&mut b).map_err(|_| "프레임 측정 파일을 읽지 못했습니다.")?;
        if blake3::hash(&b).to_hex().as_str() != HASH {
            return Err("프레임 측정 파일이 원본과 다릅니다. 앱을 다시 설치하십시오.");
        }
        // 그래픽카드 작업 시간까지 재고, 그렇게는 값이 오지 않는 컴퓨터면 프레임 간격만 잰다.
        if !record(&exe, &[], pipe)? {
            record(&exe, &["--no_track_gpu", "--no_track_display"], pipe)?;
        }
        Ok(())
    }

    /// 앱이 꺼질 때까지 잰다. `more`가 비었는데 15초 동안 값이 없으면 멈추고 false.
    fn record(exe: &std::path::Path, more: &[&str], pipe: &Arc<Mutex<File>>) -> Result<bool, &'static str> {
        let mut child = Command::new(exe)
            .args(["--output_stdout", "--no_console_stats", "--v1_metrics", "--no_track_input", "--session_name", "Undummy", "--stop_existing_session"]).args(more)
            .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).creation_flags(NO_WINDOW).spawn()
            .map_err(|_| "프레임 측정 프로그램을 실행하지 못했습니다.")?;
        let out = child.stdout.take().ok_or("프레임 측정을 시작하지 못했습니다.")?;
        let flags = Arc::new([const { AtomicBool::new(false) }; 3]);
        let [gone, done, some] = &*flags;
        let reader = {
            let (flags, pipe) = (flags.clone(), pipe.clone());
            std::thread::spawn(move || {
                let [gone, done, some] = &*flags;
                let (mut r, mut line) = (BufReader::new(out), vec![]);
                while matches!(r.read_until(b'\n', &mut line), Ok(n) if n > 0) {
                    some.store(true, Relaxed);
                    if !gone.load(Relaxed) && pipe.lock().unwrap().write_all(&line).is_err() {
                        gone.store(true, Relaxed);
                    }
                    line.clear();
                }
                done.store(true, Relaxed);
            })
        };
        let begin = Instant::now();
        let empty = || more.is_empty() && !some.load(Relaxed) && begin.elapsed() > Duration::from_secs(15);
        // 앱이 꺼지면 빈 줄을 쓸 수 없게 되고, 그때 측정도 끝낸다.
        while !gone.load(Relaxed) && !done.load(Relaxed) && !empty() {
            std::thread::sleep(Duration::from_secs(1));
            if pipe.lock().unwrap().write_all(b"\n").is_err() {
                gone.store(true, Relaxed);
            }
        }
        let (left, early) = (gone.load(Relaxed), done.load(Relaxed));
        // Windows에 기록이 계속 남지 않게 측정 세션을 닫는다.
        let _ = Command::new(exe).args(["--session_name", "Undummy", "--terminate_existing_session"]).creation_flags(NO_WINDOW).stdout(Stdio::null()).stderr(Stdio::null()).status();
        for _ in 0..30 {
            if matches!(child.try_wait(), Ok(Some(_))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = reader.join();
        if early && !left {
            return Err("프레임 측정이 중간에 끝났습니다. 다른 성능 측정 프로그램을 끄고 다시 켜십시오.");
        }
        Ok(left)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_presentmon_table() {
        let f = Frames::default();
        f.take(42);
        let mut c = None;
        f.line(&mut c, "\n");
        assert_eq!(c, None);
        f.line(&mut c, "Application,ProcessID,SwapChainAddress,Runtime,Dropped,TimeInSeconds,msInPresentAPI,msBetweenPresents,msGPUActive\r\n");
        for l in ["EscapeFromTarkov.exe,42,0x1,DXGI,0,1.5,0.1,8.25,7.5\r\n", "dwm.exe,7,0x2,DXGI,0,1.5,0.1,16.6,1\n", "a,b.exe,42,0x1,DXGI,0,1.5,0.1,9,8\n", "잘린,줄\n", "x.exe,42,0x1,DXGI,0,1.5,0.1,NA,1\n"] {
            f.line(&mut c, l);
        }
        assert_eq!(f.take(42), [(8.25, 7.5), (9.0, 8.0)]);
        assert!(f.take(42).is_empty());
    }

    #[test]
    fn the_bundled_file_is_the_pinned_one() {
        let b = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../app/vendor/PresentMon.exe")).unwrap();
        assert_eq!(blake3::hash(&b).to_hex().as_str(), HASH);
    }
}

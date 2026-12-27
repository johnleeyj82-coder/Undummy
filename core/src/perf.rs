//! 상태 진단. 2초마다 재고 최근 5분을 기억한다. 프로그램을 끄거나 바꾸지 않는다.

use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(2);
const KEEP: usize = 150;
/// 최근 1분 평균으로 판단하고, 30초가 쌓이기 전에는 판단하지 않는다.
const WINDOW: usize = 30;
const ENOUGH: usize = 15;

/// 이름이 같은 프로그램을 합친 값.
#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct App {
    pub exe: String,
    pub name: String,
    /// 전체 프로세서 대비 %.
    pub cpu: f32,
    pub mem: u64,
    pub gpu: f32,
    /// 초당 읽고 쓴 양.
    pub io: u64,
    pub count: u32,
    /// Windows가 쓰는 프로그램. 끄라고 안내하지 않는다.
    pub system: bool,
}

/// 읽지 못한 값은 None이다. 추측해서 채우지 않는다.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub cpu: Option<f32>,
    pub mem: Option<(u64, u64)>,
    pub disk: Option<f32>,
    pub gpu: Option<f32>,
    pub apps: Vec<App>,
    /// 아래는 게임 중에만 잰다.
    /// 메모리가 모자라 디스크에서 다시 읽은 페이지 수(초당).
    pub paging: Option<f32>,
    /// 쓰고 있는 그래픽 메모리.
    pub vram: Option<u64>,
    /// 기본 속도 대비 프로세서 속도(%). 100을 넘을 수 있다.
    pub clock: Option<f32>,
}

/// 실행 중인 프로세스. 프로세스를 열지 않고 목록만 읽는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Running {
    pub pid: u32,
    pub created: i64,
    pub exe: String,
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// (남은 공간, 전체)
    pub space: Option<(u64, u64)>,
    pub uptime: Option<u64>,
    pub startups: usize,
    pub gpu_temp: Option<u32>,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Issue {
    pub id: &'static str,
    /// true면 측정값으로 확인한 원인, false면 추정.
    pub sure: bool,
    pub title: String,
    pub detail: String,
    pub todo: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub ready: bool,
    pub every: u64,
    pub cpu: Vec<Option<f32>>,
    pub mem: Vec<Option<f32>>,
    pub disk: Vec<Option<f32>>,
    pub gpu: Vec<Option<f32>>,
    pub mem_used: Option<u64>,
    pub mem_total: Option<u64>,
    pub gpu_temp: Option<u32>,
    pub uptime: Option<u64>,
    pub apps: Vec<App>,
    pub issues: Vec<Issue>,
}

pub struct Monitor {
    past: Arc<Mutex<VecDeque<Sample>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

impl Default for Monitor {
    fn default() -> Monitor {
        Monitor::new()
    }
}

impl Monitor {
    pub fn new() -> Monitor {
        let m = Monitor { past: Arc::default(), stop: Arc::default() };
        let (past, stop) = (m.past.clone(), m.stop.clone());
        std::thread::spawn(move || {
            let mut meter = Meter::new();
            while !stop.load(Relaxed) {
                if let Some(s) = meter.read() {
                    let mut p = past.lock().unwrap();
                    if p.len() == KEEP {
                        p.pop_front();
                    }
                    p.push_back(s);
                    // 프로그램별 값은 판단에 쓰는 1분만 남긴다.
                    let n = p.len();
                    if n > WINDOW {
                        p[n - WINDOW - 1].apps = vec![];
                    }
                }
                std::thread::sleep(EVERY);
            }
        });
        m
    }

    pub fn health(&self, mut facts: Facts) -> Health {
        let past = self.past.lock().unwrap().clone();
        let past: Vec<Sample> = past.into();
        facts.uptime = facts.uptime.or_else(uptime);
        let last = past.last();
        let ready = past.len() >= ENOUGH;
        Health {
            ready,
            every: EVERY.as_secs(),
            cpu: past.iter().map(|s| s.cpu).collect(),
            mem: past.iter().map(|s| s.mem.map(|(u, t)| share(u, t))).collect(),
            disk: past.iter().map(|s| s.disk).collect(),
            gpu: past.iter().map(|s| s.gpu).collect(),
            mem_used: last.and_then(|s| s.mem).map(|m| m.0),
            mem_total: last.and_then(|s| s.mem).map(|m| m.1),
            gpu_temp: facts.gpu_temp,
            uptime: facts.uptime,
            apps: shortlist(average(recent(&past))),
            issues: if ready { judge(&past, &facts) } else { vec![] },
        }
    }
}

fn share(used: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (used as f64 / total as f64 * 100.0) as f32 }
}

fn recent(past: &[Sample]) -> &[Sample] {
    &past[past.len().saturating_sub(WINDOW)..]
}

fn mean(past: &[Sample], f: impl Fn(&Sample) -> Option<f32>) -> Option<f32> {
    let v: Vec<f32> = recent(past).iter().filter_map(f).collect();
    (v.len() >= ENOUGH).then(|| v.iter().sum::<f32>() / v.len() as f32)
}

/// 구간 평균. 중간에 꺼진 프로그램은 마지막 측정에 없으므로 뺀다.
fn average(past: &[Sample]) -> Vec<App> {
    let Some(last) = past.last() else { return vec![] };
    let mut sum: HashMap<&str, (f32, u64, f32, u64)> = HashMap::new();
    for a in past.iter().flat_map(|s| &s.apps) {
        let x = sum.entry(&a.exe).or_default();
        *x = (x.0 + a.cpu, x.1 + a.mem, x.2 + a.gpu, x.3 + a.io);
    }
    let n = past.len();
    last.apps.iter().map(|a| {
        let s = sum[a.exe.as_str()];
        App { cpu: s.0 / n as f32, mem: a.mem, gpu: s.2 / n as f32, io: s.3 / n as u64, ..a.clone() }
    }).collect()
}

/// 어느 기준으로 정렬해도 앞쪽에 나올 프로그램만 남긴다.
fn shortlist(apps: Vec<App>) -> Vec<App> {
    let mut keep = vec![false; apps.len()];
    let keys: [fn(&App) -> f64; 3] = [|a| a.mem as f64, |a| f64::from(a.cpu), |a| f64::from(a.gpu)];
    for key in keys {
        let mut order: Vec<usize> = (0..apps.len()).filter(|i| key(&apps[*i]) > 0.0).collect();
        order.sort_by(|a, b| key(&apps[*b]).total_cmp(&key(&apps[*a])));
        order.iter().take(8).for_each(|i| keep[*i] = true);
    }
    apps.into_iter().zip(keep).filter_map(|(a, k)| k.then_some(a)).collect()
}

fn gb(b: u64) -> String {
    if b >= 1 << 30 { format!("{:.1}GB", b as f64 / (1u64 << 30) as f64) } else { format!("{}MB", b >> 20) }
}

/// "크롬이 메모리를 6.0GB 쓰고 있습니다." 한글 이름이 아니면 조사를 정할 수 없어 다르게 적는다.
fn using(name: &str, what: &str, amount: &str) -> String {
    match name.chars().last() {
        Some(c @ '가'..='힣') => format!("{name}{} {what} {amount} 쓰고 있습니다.", if (c as u32 - 0xAC00).is_multiple_of(28) { "가" } else { "이" }),
        _ => format!("{name}: {what} {amount} 쓰는 중"),
    }
}

fn advice(a: &App) -> String {
    const BROWSERS: [&str; 7] = ["chrome.exe", "msedge.exe", "whale.exe", "firefox.exe", "brave.exe", "opera.exe", "vivaldi.exe"];
    if a.system {
        "Windows가 쓰는 프로그램이니 끄지 마십시오. 몇 분 뒤에도 그대로면 컴퓨터를 다시 시작하십시오.".into()
    } else if BROWSERS.contains(&a.exe.as_str()) {
        "안 쓰는 탭을 닫으십시오.".into()
    } else {
        "지금 쓰지 않는 프로그램이면 작업을 저장하고 종료하십시오.".into()
    }
}

/// 잠깐 튄 값이 아니라 1분 평균으로 판단한다.
pub fn judge(past: &[Sample], f: &Facts) -> Vec<Issue> {
    let apps = average(recent(past));
    let top = |key: fn(&App) -> f64| apps.iter().filter(|a| key(a) > 0.0).max_by(|a, b| key(a).total_cmp(&key(b)));
    let mut out = vec![];
    let mut add = |id, sure, title: String, detail: String, todo: String| out.push(Issue { id, sure, title, detail, todo });

    if let (Some(avg), Some((used, total))) = (mean(past, |s| s.mem.map(|(u, t)| share(u, t))), past.last().and_then(|s| s.mem)) {
        if avg >= 85.0 {
            let t = top(|a| a.mem as f64);
            add("mem", avg >= 90.0,
                t.map_or("메모리가 거의 찼습니다.".into(), |a| using(&a.name, "메모리를", &gb(a.mem))),
                format!("전체 {} 중 {} 사용 중입니다. 메모리가 차면 프로그램을 바꿀 때마다 멈칫합니다.", gb(total), gb(used)),
                t.map(advice).unwrap_or_default());
        }
    }
    if let Some(avg) = mean(past, |s| s.cpu).filter(|v| *v >= 80.0) {
        let t = top(|a| f64::from(a.cpu));
        add("cpu", true,
            t.map_or("프로세서 사용률이 높습니다.".into(), |a| using(&a.name, "프로세서를", &format!("{:.0}%", a.cpu))),
            format!("최근 1분 평균 {avg:.0}%입니다. 영상 변환이나 압축 같은 작업 중이면 정상입니다."),
            t.map(advice).unwrap_or_default());
    }
    if let Some(avg) = mean(past, |s| s.disk).filter(|v| *v >= 90.0) {
        let t = top(|a| a.io as f64);
        add("disk", true, "디스크가 쉬지 않고 읽고 쓰는 중입니다.".into(),
            format!("최근 1분 평균 {avg:.0}%입니다.{}", t.map_or(String::new(), |a| format!(" 가장 많이 읽고 쓴 프로그램은 {}입니다(추정).", a.name))),
            "Windows 업데이트나 백신 검사라면 끝날 때까지 기다리십시오.".into());
    }
    if let Some(t) = f.gpu_temp.filter(|t| *t >= 85) {
        add("heat", true, format!("그래픽카드 온도가 {t}°C입니다."), "뜨거우면 스스로 속도를 낮춥니다.".into(), "통풍구를 막는 물건을 치우고 먼지를 확인하십시오.".into());
    }
    if let Some(avg) = mean(past, |s| s.gpu).filter(|v| *v >= 90.0) {
        let t = top(|a| f64::from(a.gpu));
        add("gpu", false, format!("그래픽카드를 {avg:.0}% 쓰고 있습니다."),
            format!("{}게임이나 영상 편집 중이면 정상입니다.", t.map_or(String::new(), |a| format!("가장 많이 쓰는 프로그램은 {}입니다. ", a.name))),
            "게임이 끊기면 그래픽 설정을 한 단계 낮추십시오.".into());
    }
    if let Some((free, total)) = f.space.filter(|(free, total)| *total > 0 && share(*free, *total) < 10.0) {
        add("space", share(free, total) < 3.0, format!("Windows 드라이브에 {} 남았습니다.", gb(free)),
            format!("전체 {}의 {:.0}%입니다. 공간이 적으면 업데이트가 실패하고 느려질 수 있습니다.", gb(total), share(free, total)), "용량 정리에서 줄일 파일을 확인하십시오.".into());
    }
    if let Some(days) = f.uptime.map(|s| s / 86_400).filter(|d| *d >= 7) {
        add("uptime", false, format!("{days}일 동안 다시 시작하지 않았습니다."), "오래 켜 두면 프로그램이 돌려주지 않은 메모리가 쌓일 수 있습니다.".into(),
            "'시스템 종료'가 아니라 '다시 시작'을 누르십시오.".into());
    }
    if f.startups >= 10 {
        add("startup", false, format!("시작 프로그램이 {}개 켜져 있습니다.", f.startups), "Windows를 켠 직후 몇 분 동안 느릴 수 있습니다.".into(), "필요 없는 항목을 Windows 설정에서 끄십시오.".into());
    }
    out.sort_by_key(|i| !i.sure);
    out
}

/// 이름을 아는 게임. 이 프로그램들은 이름을 알아내려고 열지도 않는다.
pub fn game_name(exe: &str) -> Option<&'static str> {
    Some(match exe {
        "escapefromtarkov.exe" => "타르코프",
        "escapefromtarkovarena.exe" => "타르코프 아레나",
        "tslgame.exe" => "배틀그라운드",
        "league of legends.exe" => "리그 오브 레전드",
        "valorant-win64-shipping.exe" => "발로란트",
        "overwatch.exe" => "오버워치",
        "cs2.exe" => "카운터 스트라이크 2",
        "r5apex.exe" | "r5apex_dx12.exe" => "에이펙스 레전드",
        "fortniteclient-win64-shipping.exe" => "포트나이트",
        "gta5.exe" | "gta5_enhanced.exe" => "GTA 5",
        "eldenring.exe" => "엘든 링",
        "lostark.exe" => "로스트아크",
        "maplestory.exe" => "메이플스토리",
        "fczf.exe" | "fc26.exe" | "fc27.exe" => "FC",
        "suddenattack.exe" => "서든어택",
        "cyberpunk2077.exe" => "사이버펑크 2077",
        "minecraft.windows.exe" => "마인크래프트",
        "rainbowsix.exe" | "rainbowsix_vulkan.exe" => "레인보우 식스 시즈",
        _ => return None,
    })
}

/// 명령줄에서 실행 파일 경로만 꺼낸다.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn exe_of(cmd: &str) -> Option<String> {
    let c = cmd.trim();
    if let Some(r) = c.strip_prefix('"') {
        return r.split('"').next().map(Into::into);
    }
    let end = c.to_ascii_lowercase().find(".exe")? + 4;
    Some(c[..end].into())
}

#[cfg(not(windows))]
pub struct Meter;
#[cfg(not(windows))]
impl Meter {
    fn new() -> Meter { Meter }
    pub fn for_game() -> Meter { Meter }
    pub fn read(&mut self) -> Option<Sample> { None }
}
#[cfg(not(windows))]
pub fn running() -> Vec<Running> { vec![] }
#[cfg(not(windows))]
fn uptime() -> Option<u64> { None }
#[cfg(not(windows))]
pub fn gpu_temp() -> Option<u32> { None }

#[cfg(windows)]
use win::uptime;
#[cfg(windows)]
pub use win::{gpu_temp, running, Meter};
#[cfg(windows)]
pub(crate) use win::description;

#[cfg(windows)]
mod win {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
    use windows_sys::Win32::System::Performance::*;
    use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    pub fn uptime() -> Option<u64> {
        // SAFETY: 인자가 없는 조회 함수.
        Some(unsafe { GetTickCount64() } / 1000)
    }

    fn memory() -> Option<(u64, u64)> {
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..unsafe { std::mem::zeroed() } };
        // SAFETY: dwLength를 채운 유효한 구조체를 넘긴다.
        (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then(|| (m.ullTotalPhys - m.ullAvailPhys, m.ullTotalPhys))
    }

    /// 파일 설명(작업 관리자에 나오는 이름).
    pub(crate) fn description(path: &str) -> Option<String> {
        let w = wide(path);
        // SAFETY: Windows가 알려준 크기의 버퍼에 쓰고, 돌려받은 포인터는 그 버퍼 안에서만 읽는다.
        unsafe {
            let n = GetFileVersionInfoSizeW(w.as_ptr(), std::ptr::null_mut());
            if n == 0 {
                return None;
            }
            let mut buf = vec![0u8; n as usize];
            if GetFileVersionInfoW(w.as_ptr(), 0, n, buf.as_mut_ptr().cast()) == 0 {
                return None;
            }
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            if VerQueryValueW(buf.as_ptr().cast(), wide(r"\VarFileInfo\Translation").as_ptr(), &mut p, &mut len) == 0 || len < 4 {
                return None;
            }
            let lang = std::slice::from_raw_parts(p.cast::<u16>(), 2);
            let key = wide(&format!(r"\StringFileInfo\{:04x}{:04x}\FileDescription", lang[0], lang[1]));
            if VerQueryValueW(buf.as_ptr().cast(), key.as_ptr(), &mut p, &mut len) == 0 || len < 2 {
                return None;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p.cast::<u16>(), len as usize));
            Some(s.trim_matches(['\0', ' ']).to_string()).filter(|s| !s.is_empty() && s.chars().count() <= 60)
        }
    }

    fn image(pid: usize) -> Option<String> {
        // SAFETY: 조회 권한만 요청하고 연 핸들은 바로 닫는다.
        unsafe {
            let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid as u32);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
            CloseHandle(h);
            (ok != 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
        }
    }

    /// NtQuerySystemInformation(SystemProcessInformation)의 한 항목. 작업 관리자와 같은 값이다.
    #[repr(C)]
    struct Raw {
        next: u32,
        threads: u32,
        private: i64,
        faults: u32,
        high: u32,
        cycles: u64,
        created: i64,
        user: i64,
        kernel: i64,
        name_len: u16,
        name_max: u16,
        name: *const u16,
        priority: i32,
        pid: usize,
        parent: usize,
        handles: u32,
        session: u32,
        key: usize,
        sizes: [usize; 2],
        page_faults: u32,
        memory: [usize; 9],
        ops: [i64; 3],
        read: i64,
        written: i64,
        other: i64,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(class: i32, out: *mut core::ffi::c_void, len: u32, need: *mut u32) -> i32;
    }

    struct Proc { pid: usize, created: i64, exe: String, busy: i64, mem: u64, io: i64 }

    fn processes(buf: &mut Vec<u64>) -> Option<Vec<Proc>> {
        loop {
            let mut need = 0;
            // SAFETY: buf는 8바이트로 정렬돼 있고 실제 길이를 넘긴다.
            let s = unsafe { NtQuerySystemInformation(5, buf.as_mut_ptr().cast(), (buf.len() * 8) as u32, &mut need) };
            match s as u32 {
                0 => break,
                0xC000_0004 => buf.resize(need as usize / 8 + 8192, 0),
                _ => return None,
            }
        }
        let (mut at, mut out) = (0usize, vec![]);
        loop {
            // SAFETY: Windows가 채운 항목이고 next가 다음 항목의 위치다. 이름 포인터는 같은 버퍼를 가리킨다.
            let r = unsafe { &*buf.as_ptr().cast::<u8>().add(at).cast::<Raw>() };
            let exe = if r.name.is_null() { String::new() } else { String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(r.name, r.name_len as usize / 2) }) };
            out.push(Proc { pid: r.pid, created: r.created, exe: exe.to_lowercase(), busy: r.user + r.kernel, mem: r.private.max(0) as u64, io: r.read + r.written });
            if r.next == 0 {
                return Some(out);
            }
            at += r.next as usize;
        }
    }

    pub fn running() -> Vec<Running> {
        processes(&mut vec![0; 1 << 16]).unwrap_or_default().into_iter().map(|p| Running { pid: p.pid as u32, created: p.created, exe: p.exe }).collect()
    }

    /// 성능 카운터 하나(와일드카드).
    struct Counter { query: PDH_HQUERY, counter: PDH_HCOUNTER }

    impl Counter {
        fn new(path: &str) -> Option<Counter> {
            let (mut query, mut counter) = (std::ptr::null_mut(), std::ptr::null_mut());
            // SAFETY: 출력 포인터가 모두 유효하고, 실패하면 연 쿼리를 닫는다.
            unsafe {
                if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                    return None;
                }
                if PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                PdhCollectQueryData(query);
            }
            Some(Counter { query, counter })
        }

        fn read(&self) -> Option<Vec<(String, f64)>> {
            let (mut len, mut n) = (0u32, 0u32);
            // SAFETY: 먼저 필요한 크기를 묻고 그 크기 이상의 정렬된 버퍼를 넘긴다. 이름은 그 버퍼 안에 있다.
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return None;
                }
                let first = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut len, &mut n, std::ptr::null_mut());
                if first != PDH_MORE_DATA {
                    return None;
                }
                let mut buf = vec![0u64; len as usize / 8 + 1];
                let items = buf.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
                if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut len, &mut n, items) != 0 {
                    return None;
                }
                Some(std::slice::from_raw_parts(items, n as usize).iter().filter(|i| i.FmtValue.CStatus <= 1).map(|i| {
                    let mut e = 0;
                    while *i.szName.add(e) != 0 {
                        e += 1;
                    }
                    (String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, e)), i.FmtValue.Anonymous.doubleValue)
                }).collect())
            }
        }
    }

    impl Drop for Counter {
        fn drop(&mut self) {
            // SAFETY: new에서 연 쿼리를 한 번만 닫는다.
            unsafe { PdhCloseQuery(self.query) };
        }
    }

    pub struct Meter {
        buf: Vec<u64>,
        last: Option<(Instant, HashMap<(usize, i64), (i64, i64)>)>,
        cores: f64,
        disk: Option<Counter>,
        gpu: Option<Counter>,
        paging: Option<Counter>,
        vram: Option<Counter>,
        clock: Option<Counter>,
        names: HashMap<String, String>,
    }

    /// 이 프로그램들은 Windows가 쓴다.
    fn windows_part(exe: &str) -> Option<&'static str> {
        Some(match exe {
            "system" | "registry" | "smss.exe" | "csrss.exe" | "wininit.exe" | "winlogon.exe" | "services.exe" | "lsass.exe" | "secure system" | "memory compression"
            | "fontdrvhost.exe" | "sihost.exe" | "ctfmon.exe" | "conhost.exe" | "runtimebroker.exe" | "taskhostw.exe" | "wmiprvse.exe" | "dllhost.exe" => "Windows 시스템",
            "svchost.exe" => "Windows 서비스",
            "dwm.exe" => "Windows 화면 표시",
            "explorer.exe" => "Windows 탐색기",
            "msmpeng.exe" | "mssense.exe" | "nissrv.exe" => "Windows 보안",
            "searchindexer.exe" | "searchprotocolhost.exe" | "searchfilterhost.exe" | "searchhost.exe" => "Windows 검색",
            "tiworker.exe" | "trustedinstaller.exe" => "Windows 업데이트",
            "startmenuexperiencehost.exe" | "shellexperiencehost.exe" | "textinputhost.exe" | "applicationframehost.exe" | "widgets.exe" => "Windows 화면 구성",
            "compattelrunner.exe" => "Windows 호환성 검사",
            _ => return None,
        })
    }

    /// 흔히 부르는 이름.
    fn known(exe: &str) -> Option<&'static str> {
        if let Some(g) = super::game_name(exe) {
            return Some(g);
        }
        Some(match exe {
            "beservice.exe" | "beservice_x64.exe" | "easyanticheat.exe" | "easyanticheat_eos.exe" | "vgc.exe" | "vgtray.exe" => "안티치트",
            "chrome.exe" => "크롬",
            "msedge.exe" => "엣지",
            "whale.exe" => "네이버 웨일",
            "firefox.exe" => "파이어폭스",
            "kakaotalk.exe" => "카카오톡",
            "discord.exe" => "디스코드",
            "steam.exe" | "steamwebhelper.exe" => "스팀",
            _ => return None,
        })
    }

    impl Meter {
        pub fn new() -> Meter {
            Meter {
                buf: vec![0; 1 << 16], last: None, cores: std::thread::available_parallelism().map_or(1, |n| n.get()) as f64,
                disk: Counter::new(r"\PhysicalDisk(*)\% Idle Time"), gpu: Counter::new(r"\GPU Engine(*)\Utilization Percentage"), paging: None, vram: None, clock: None, names: HashMap::new(),
            }
        }

        /// 버벅임 원인을 찾는 데 필요한 값까지 잰다.
        pub fn for_game() -> Meter {
            Meter {
                paging: Counter::new(r"\Memory\Pages Input/sec"), vram: Counter::new(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                clock: Counter::new(r"\Processor Information(_Total)\% Processor Performance"), ..Meter::new()
            }
        }

        /// 두 번째 측정부터 값이 나온다.
        pub fn read(&mut self) -> Option<Sample> {
            let list = processes(&mut self.buf)?;
            let now = Instant::now();
            let before = self.last.replace((now, list.iter().map(|p| ((p.pid, p.created), (p.busy, p.io))).collect()));
            let disk = self.disk.as_ref().and_then(Counter::read).and_then(|v| {
                v.into_iter().filter(|(n, _)| n != "_Total").map(|(_, idle)| (100.0 - idle).clamp(0.0, 100.0) as f32).reduce(f32::max)
            });
            let (mut engines, mut by_pid): (HashMap<String, f64>, HashMap<usize, f64>) = Default::default();
            let gpu = self.gpu.as_ref().and_then(Counter::read);
            for (name, v) in gpu.iter().flatten() {
                // pid_1234_luid_0x…_phys_0_eng_3_engtype_3D
                let Some((pid, engine)) = name.strip_prefix("pid_").and_then(|r| r.split_once('_')) else { continue };
                *engines.entry(engine.into()).or_default() += v;
                let top = by_pid.entry(pid.parse().unwrap_or(0)).or_default();
                *top = top.max(*v);
            }
            let gpu = gpu.map(|_| engines.into_values().fold(0.0, f64::max).clamp(0.0, 100.0) as f32);
            let top = |c: &Option<Counter>| c.as_ref().and_then(Counter::read).and_then(|v| v.into_iter().map(|x| x.1).reduce(f64::max));
            let (paging, vram, clock) = (top(&self.paging), top(&self.vram), top(&self.clock));
            let (then, old) = before?;
            let secs = now.duration_since(then).as_secs_f64().max(0.1);
            let span = secs * 1e7 * self.cores;

            let mut apps: HashMap<String, App> = HashMap::new();
            let mut idle = None;
            for p in &list {
                let (busy, io) = old.get(&(p.pid, p.created)).map_or((0, 0), |(b, i)| ((p.busy - b).max(0), (p.io - i).max(0)));
                if p.pid == 0 {
                    idle = Some(busy as f64 / span * 100.0);
                    continue;
                }
                // Windows 부품은 하는 일이 같은 것끼리 합친다.
                let part = windows_part(&p.exe);
                let key = part.map_or_else(|| p.exe.clone(), Into::into);
                let name = match part {
                    Some(n) => n.to_string(),
                    None if known(&p.exe).is_some() => known(&p.exe).unwrap_or_default().to_string(),
                    None => self.names.entry(p.exe.clone()).or_insert_with(|| {
                        image(p.pid).and_then(|i| description(&i)).unwrap_or_else(|| p.exe.trim_end_matches(".exe").to_string())
                    }).clone(),
                };
                let a = apps.entry(key.clone()).or_insert_with(|| App { exe: key, name, system: part.is_some(), ..App::default() });
                a.cpu += (busy as f64 / span * 100.0) as f32;
                a.mem += p.mem;
                a.io += (io as f64 / secs) as u64;
                a.gpu = (a.gpu + by_pid.get(&p.pid).copied().unwrap_or(0.0) as f32).min(100.0);
                a.count += 1;
            }
            Some(Sample { cpu: idle.map(|i| (100.0 - i).clamp(0.0, 100.0) as f32), mem: memory(), disk, gpu, apps: apps.into_values().collect(),
                paging: paging.map(|v| v as f32), vram: vram.map(|v| v as u64), clock: clock.map(|v| v as f32) })
        }
    }

    /// NVIDIA 드라이버가 알려주는 그래픽카드 온도. 다른 제품은 관리자 권한 없이 읽을 수 없어 None이다.
    pub fn gpu_temp() -> Option<u32> {
        type Init = unsafe extern "C" fn() -> i32;
        type Device = unsafe extern "C" fn(u32, *mut *mut core::ffi::c_void) -> i32;
        type Temp = unsafe extern "C" fn(*mut core::ffi::c_void, i32, *mut u32) -> i32;
        static NVML: std::sync::OnceLock<Option<(usize, Temp)>> = std::sync::OnceLock::new();
        // SAFETY: NVIDIA가 문서로 정한 함수 모양이고 시스템 폴더의 nvml.dll만 연다.
        unsafe {
            let (dev, temp) = (*NVML.get_or_init(|| {
                let dll = LoadLibraryExW(wide("nvml.dll").as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
                if dll.is_null() {
                    return None;
                }
                let init: Init = std::mem::transmute(GetProcAddress(dll, c"nvmlInit_v2".as_ptr().cast())?);
                let device: Device = std::mem::transmute(GetProcAddress(dll, c"nvmlDeviceGetHandleByIndex_v2".as_ptr().cast())?);
                let temp: Temp = std::mem::transmute(GetProcAddress(dll, c"nvmlDeviceGetTemperature".as_ptr().cast())?);
                let mut h = std::ptr::null_mut();
                (init() == 0 && device(0, &mut h) == 0).then_some((h as usize, temp))
            }))?;
            let mut t = 0;
            (temp(dev as *mut _, 0, &mut t) == 0 && t > 0).then_some(t)
        }
    }

    #[cfg(test)]
    #[test]
    fn reads_this_computer() {
        assert_eq!((size_of::<Raw>(), std::mem::offset_of!(Raw, pid), std::mem::offset_of!(Raw, read)), (256, 80, 232));
        let mut m = Meter::new();
        assert!(m.read().is_none());
        std::thread::sleep(Duration::from_millis(1200));
        let t = Instant::now();
        let s = m.read().unwrap();
        println!("cost {:?}, cpu {:?}, mem {:?}, disk {:?}, gpu {:?}, temp {:?}, up {:?}", t.elapsed(), s.cpu, s.mem, s.disk, s.gpu, gpu_temp(), uptime());
        let mut top = s.apps.clone();
        top.sort_by_key(|a| std::cmp::Reverse(a.mem));
        top.iter().take(6).for_each(|a| println!("{a:?}"));
        println!("{:?}", crate::startup::list());
        let (used, total) = s.mem.unwrap();
        assert!(used < total && s.cpu.is_some() && s.disk.is_some() && s.apps.len() > 5);
        assert!(s.apps.iter().map(|a| a.mem).sum::<u64>() < total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: u64 = 1 << 30;

    fn app(exe: &str, name: &str, cpu: f32, mem: u64, system: bool) -> App {
        App { exe: exe.into(), name: name.into(), cpu, mem, count: 1, system, ..App::default() }
    }
    fn flat(cpu: f32, used: u64, disk: Option<f32>, n: usize) -> Vec<Sample> {
        vec![Sample { cpu: Some(cpu), mem: Some((used, 16 * G)), disk, apps: vec![app("chrome.exe", "크롬", 5.0, 6 * G, false), app("Windows 서비스", "Windows 서비스", 70.0, G, true)], ..Sample::default() }; n]
    }

    #[test]
    fn names_the_cause_in_plain_words() {
        let i = judge(&flat(20.0, 15 * G, None, 30), &Facts::default());
        assert_eq!((i.len(), i[0].id, i[0].sure), (1, "mem", true));
        assert_eq!(i[0].title, "크롬이 메모리를 6.0GB 쓰고 있습니다.");
        assert_eq!(i[0].todo, "안 쓰는 탭을 닫으십시오.");
        // Windows 부품은 끄라고 하지 않는다.
        assert!(judge(&flat(95.0, 4 * G, None, 30), &Facts::default())[0].todo.contains("끄지 마십시오"));
    }

    #[test]
    fn short_spikes_are_not_a_cause() {
        let mut s = flat(10.0, 4 * G, Some(5.0), 30);
        s.extend(flat(100.0, 4 * G, Some(100.0), 5));
        assert!(judge(&s, &Facts::default()).is_empty());
        assert!(judge(&flat(100.0, 4 * G, None, 5), &Facts::default()).is_empty());
    }

    #[test]
    fn guesses_come_last_and_missing_values_are_ignored() {
        let f = Facts { space: Some((10 * G, 500 * G)), uptime: Some(9 * 86_400), startups: 12, gpu_temp: None };
        let i = judge(&flat(10.0, 4 * G, None, 30), &f);
        assert_eq!(i.iter().map(|x| (x.id, x.sure)).collect::<Vec<_>>(), [("space", true), ("uptime", false), ("startup", false)]);
        assert!(judge(&[], &Facts::default()).is_empty());
    }

    #[test]
    fn command_lines() {
        assert_eq!(exe_of(r#""C:\Program Files\A b\a.exe" --min"#).as_deref(), Some(r"C:\Program Files\A b\a.exe"));
        assert_eq!(exe_of(r"C:\x\y.EXE /s").as_deref(), Some(r"C:\x\y.EXE"));
        assert_eq!(exe_of("rundll32"), None);
    }
}

use crate::boost::{hands_off, Os};
use undummy_core::perf::Running;
use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Power::{PowerGetActiveScheme, PowerSetActiveScheme};
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

/// 맨 앞 창의 프로세스 번호와, 창이 모니터를 꽉 채우는지. 창만 조회하고 프로세스는 열지 않는다.
pub fn foreground() -> Option<(u32, bool)> {
    // SAFETY: 창 핸들은 Windows가 준 값이고 구조체는 크기를 채워 넘긴다.
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(w, &mut pid);
        let mut r: RECT = std::mem::zeroed();
        let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
        let full = GetWindowRect(w, &mut r) != 0 && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut m) != 0
            && r.left <= m.rcMonitor.left && r.top <= m.rcMonitor.top && r.right >= m.rcMonitor.right && r.bottom >= m.rcMonitor.bottom;
        (pid != 0).then_some((pid, full))
    }
}

pub fn plan() -> Option<u128> {
    // SAFETY: 받은 포인터는 읽은 뒤 LocalFree로 돌려준다.
    unsafe {
        let mut p: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(std::ptr::null_mut(), &mut p) != 0 || p.is_null() {
            return None;
        }
        let g = *p;
        LocalFree(p.cast());
        Some(u128::from(g.data1) << 96 | u128::from(g.data2) << 80 | u128::from(g.data3) << 64 | u128::from(u64::from_be_bytes(g.data4)))
    }
}

pub struct Windows;

/// 설정 권한만 요청해 연다. 그 사이 다른 프로그램이 같은 번호를 받았으면 None.
fn open(pid: u32, created: i64) -> Option<HANDLE> {
    // SAFETY: 연 핸들은 여기서 닫거나 부른 쪽이 닫는다.
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut t: [FILETIME; 4] = std::mem::zeroed();
        let [a, b, c, d] = &mut t;
        let same = GetProcessTimes(h, a, b, c, d) != 0 && (i64::from(a.dwHighDateTime) << 32 | i64::from(a.dwLowDateTime)) == created;
        if !same {
            CloseHandle(h);
        }
        same.then_some(h)
    }
}

/// 효율 모드. 작업 관리자의 '효율 모드'와 같은 설정이다. `on`이 아니면 Windows가 정하게 돌려준다.
unsafe fn efficiency(h: HANDLE, on: bool) {
    let bit = if on { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 };
    let s = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: bit, StateMask: bit };
    SetProcessInformation(h, ProcessPowerThrottling, (&raw const s).cast(), size_of_val(&s) as u32);
}

impl Os for Windows {
    fn plan(&self) -> Option<u128> {
        plan()
    }

    fn set_plan(&self, p: u128) -> bool {
        // SAFETY: 유효한 GUID를 넘긴다. 없는 계획이면 Windows가 오류를 돌려주고 바뀌지 않는다.
        unsafe { PowerSetActiveScheme(std::ptr::null_mut(), &GUID::from_u128(p)) == 0 }
    }

    fn lower(&self, p: &Running, inherited: bool) -> Option<u32> {
        if hands_off(&p.exe) {
            return None;
        }
        let h = open(p.pid, p.created)?;
        // SAFETY: 방금 연 핸들이고 여기서 닫는다.
        unsafe {
            let old = GetPriorityClass(h);
            let ok = matches!(old, NORMAL_PRIORITY_CLASS | ABOVE_NORMAL_PRIORITY_CLASS | HIGH_PRIORITY_CLASS) && SetPriorityClass(h, BELOW_NORMAL_PRIORITY_CLASS) != 0;
            let child = inherited && old == BELOW_NORMAL_PRIORITY_CLASS;
            if ok || child {
                efficiency(h, true);
            }
            CloseHandle(h);
            if child { Some(NORMAL_PRIORITY_CLASS) } else { ok.then_some(old) }
        }
    }

    fn raise(&self, pid: u32, created: i64, class: u32) {
        if let Some(h) = open(pid, created) {
            // SAFETY: 방금 연 핸들이고 여기서 닫는다.
            unsafe {
                SetPriorityClass(h, class);
                efficiency(h, false);
                CloseHandle(h);
            }
        }
    }

    /// 코어 묶음 하나에만 큰 캐시가 있는 라이젠. '균형 조정'이어야 게임이 빠른 쪽 코어에 배정된다.
    fn keeps_plan(&self) -> bool {
        let name: String = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
            .and_then(|k| k.get_value("ProcessorNameString")).unwrap_or_default();
        ["7900X3D", "7950X3D", "9900X3D", "9950X3D", "7945HX3D", "9955HX3D"].iter().any(|n| name.contains(n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    #[test]
    fn a_program_gets_its_priority_back() {
        let mut c = std::process::Command::new("ping").args(["-n", "30", "127.0.0.1"]).creation_flags(NORMAL_PRIORITY_CLASS).stdout(std::process::Stdio::null()).spawn().unwrap();
        let p = undummy_core::perf::running().into_iter().find(|p| p.pid == c.id()).unwrap();
        let class = || {
            let h = open(p.pid, p.created).unwrap();
            // SAFETY: 방금 연 핸들이다.
            unsafe { let v = GetPriorityClass(h); CloseHandle(h); v }
        };
        let was = class();
        let old = Windows.lower(&p, false);
        assert_eq!((old, class()), (Some(was), BELOW_NORMAL_PRIORITY_CLASS));
        assert_eq!(Windows.lower(&p, false), None);
        // 낮춰 둔 프로그램이 새로 띄운 것도 끝나면 보통으로 돌아간다.
        assert_eq!(Windows.lower(&p, true), Some(NORMAL_PRIORITY_CLASS));
        Windows.raise(p.pid, p.created, was);
        assert_eq!(class(), was);
        assert!(open(p.pid, p.created + 1).is_none());
        c.kill().unwrap();
        c.wait().unwrap();
    }

    #[test]
    fn the_power_plan_is_readable() {
        let p = plan().unwrap();
        assert!(Windows.set_plan(p) && plan() == Some(p));
    }
}

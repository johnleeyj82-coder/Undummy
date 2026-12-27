//! 게임 전 점검. 설정을 읽기만 하고, 바꾸는 일은 Windows 화면에서 사용자가 한다.

use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub ok: bool,
    pub title: String,
    pub detail: String,
    /// 바꿀 수 있는 Windows 화면. 없으면 None.
    pub open: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
struct Facts {
    game_mode: Option<bool>,
    recording: Option<bool>,
    /// (지금 주사율, 가능한 최고 주사율)
    screens: Vec<(u32, u32)>,
    /// 실제 메모리와, 메모리와 페이지 파일을 더한 한도.
    memory: Option<(u64, u64)>,
    sticks: Option<usize>,
    /// 배터리로 쓰는 중인지.
    battery: Option<bool>,
    saver: Option<bool>,
}

/// 읽지 못한 항목은 만들지 않는다.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn judge(f: &Facts, tarkov: bool) -> Vec<Check> {
    const GB: u64 = 1 << 30;
    let mut v = vec![];
    let mut add = |ok: bool, title: &str, good: &str, bad: String, open: Option<&'static str>| {
        v.push(Check { ok, title: title.into(), detail: if ok { good.into() } else { bad }, open: open.filter(|_| !ok) });
    };
    if let Some(on) = f.game_mode {
        add(on, "Windows 게임 모드", "켜져 있습니다.", "꺼져 있습니다. 켜면 게임 중에 Windows 업데이트 설치가 미뤄집니다.".into(), Some("gamemode"));
    }
    if let Some(on) = f.recording {
        add(!on, "게임 자동 녹화", "꺼져 있습니다.", "항상 녹화 중입니다. 쓰지 않으면 끄는 편이 좋습니다.".into(), Some("captures"));
    }
    if let Some(&(now, best)) = f.screens.iter().filter(|s| s.1 >= s.0 + 10).max_by_key(|s| s.1 - s.0) {
        add(false, "모니터 주사율", "", format!("{now}Hz로 쓰고 있습니다. 이 모니터는 {best}Hz까지 됩니다."), Some("display"));
    } else if let Some(s) = f.screens.iter().max() {
        add(true, "모니터 주사율", &format!("{}Hz. 이 해상도에서 가장 높습니다.", s.0), String::new(), None);
    }
    if let Some((ram, limit)) = f.memory {
        let gb = (ram as f64 / GB as f64).round() as u64;
        let small = gb < 16 || tarkov && gb < 32;
        add(!small, "메모리 용량", &format!("{gb}GB"), if tarkov { format!("{gb}GB. 타르코프 스트리츠 같은 큰 맵은 32GB를 권합니다.") } else { format!("{gb}GB. 요즘 게임에는 부족할 수 있습니다.") }, None);
        // 메모리가 넉넉하면 페이지 파일이 작아도 문제가 드물다.
        if gb < 32 {
            add(limit.saturating_sub(ram) >= 4 * GB, "가상 메모리", "충분합니다.", "너무 작습니다. 메모리가 차면 게임이 꺼질 수 있습니다. '시스템이 관리하는 크기'를 권합니다.".into(), Some("memory"));
        }
    }
    if let Some(n) = f.sticks {
        add(n >= 2, "메모리 개수", &format!("{n}개 꽂혀 있습니다."), "1개만 꽂혀 있습니다. 같은 용량이라도 2개를 꽂으면 게임이 더 빨라지는 경우가 많습니다.".into(), None);
    }
    if let Some(b) = f.battery {
        add(!b, "전원", "충전기에 연결돼 있습니다.", "배터리로 쓰는 중입니다. 게임할 때는 충전기를 꽂으십시오.".into(), None);
    }
    if f.saver == Some(true) {
        add(false, "전원 계획", "", "절전으로 설정돼 있어 프로세서가 느립니다. '균형 조정'으로 바꾸십시오.".into(), Some("power"));
    }
    // 손볼 것부터.
    v.sort_by_key(|c| c.ok);
    v
}

#[cfg(not(windows))]
pub fn run(_: bool) -> Vec<Check> {
    vec![]
}

#[cfg(windows)]
pub fn run(tarkov: bool) -> Vec<Check> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION};
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    let read = |key: &str, name: &str| RegKey::predef(HKEY_CURRENT_USER).open_subkey(key).and_then(|k| k.get_value::<u32, _>(name)).ok();
    // SAFETY: 크기를 채운 구조체를 넘긴다.
    let (memory, power) = unsafe {
        let mut p: PERFORMANCE_INFORMATION = std::mem::zeroed();
        let size = size_of_val(&p) as u32;
        let memory = (GetPerformanceInfo(&mut p, size) != 0).then(|| ((p.PhysicalTotal * p.PageSize) as u64, (p.CommitLimit * p.PageSize) as u64));
        let mut s: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (memory, (GetSystemPowerStatus(&mut s) != 0).then_some(s))
    };
    let f = Facts {
        // 값이 없으면 Windows 기본값인 켜짐이다.
        game_mode: Some(read(r"Software\Microsoft\GameBar", "AutoGameModeEnabled") != Some(0)),
        recording: Some(read(r"Software\Microsoft\Windows\CurrentVersion\GameDVR", "HistoricalCaptureEnabled") == Some(1)),
        screens: undummy_core::specs::refresh_rates(),
        memory,
        sticks: undummy_core::specs::memory_sticks(),
        // 배터리가 없는 컴퓨터(128)나 알 수 없음(255)이면 항목을 만들지 않는다.
        battery: power.filter(|p| p.BatteryFlag & 128 == 0 && p.ACLineStatus <= 1).map(|p| p.ACLineStatus == 0),
        saver: crate::win::plan().map(|p| p == 0xa1841308_3541_4fab_bc81_f71556f20b4a),
    };
    judge(&f, tarkov)
}

#[cfg(test)]
mod tests {
    use super::*;
    const GB: u64 = 1 << 30;

    #[test]
    fn problems_come_first_and_unknown_values_are_left_out() {
        assert!(judge(&Facts::default(), true).is_empty());
        let f = Facts { game_mode: Some(true), screens: vec![(60, 60), (60, 165)], memory: Some((16 * GB, 17 * GB)), sticks: Some(2), battery: Some(false), saver: Some(false), ..Facts::default() };
        let v = judge(&f, true);
        let bad: Vec<_> = v.iter().take_while(|c| !c.ok).map(|c| c.title.as_str()).collect();
        assert_eq!(bad, ["모니터 주사율", "메모리 용량", "가상 메모리"]);
        assert!(v[0].detail.contains("165Hz") && v[3..].iter().all(|c| c.ok && c.open.is_none()));
        assert!(judge(&f, false).iter().any(|c| c.title == "메모리 용량" && c.ok));
    }
}

//! 컴퓨터 사양. 일련번호와 컴퓨터 이름은 읽지 않는다.

#![cfg_attr(not(windows), allow(dead_code))]

use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Spec {
    pub icon: &'static str,
    pub label: String,
    /// 읽지 못했으면 None. 화면에는 "확인 불가"로 표시한다.
    pub value: Option<String>,
    pub detail: String,
}

fn spec(icon: &'static str, label: &str, value: Option<String>, detail: Vec<Option<String>>) -> Spec {
    Spec {
        icon,
        label: label.into(),
        value: value.map(|v| v.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|v| !v.is_empty()),
        detail: detail.into_iter().flatten().filter(|d| !d.trim().is_empty()).collect::<Vec<_>>().join(", "),
    }
}

/// 항목이 여러 개일 때만 번호를 붙인다.
fn numbered(label: &str, i: usize, n: usize) -> String {
    if n > 1 { format!("{label} {}", i + 1) } else { label.into() }
}

/// 제조사가 표기하는 용량(1000 단위).
fn marketing_size(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 1000.0 { format!("{}TB", (gb / 100.0).round() / 10.0) } else { format!("{}GB", gb.round()) }
}

fn memory_kind(smbios: u32) -> Option<&'static str> {
    Some(match smbios {
        24 => "DDR3",
        26 => "DDR4",
        27 => "LPDDR",
        28 => "LPDDR2",
        29 => "LPDDR3",
        30 => "LPDDR4",
        34 => "DDR5",
        35 => "LPDDR5",
        _ => return None,
    })
}

#[cfg(not(windows))]
pub fn read() -> Vec<Spec> {
    ["cpu", "graphics-card", "memory", "hard-drive", "circuitry", "monitor", "windows-logo"].iter()
        .zip(["프로세서", "그래픽", "메모리", "저장장치", "메인보드", "모니터", "Windows"])
        .map(|(i, l)| spec(i, l, None, vec![])).collect()
}

#[cfg(windows)]
pub fn read() -> Vec<Spec> {
    // WMI는 스레드의 COM 상태를 바꾸므로 전용 스레드에서 읽는다.
    std::thread::spawn(win::read).join().unwrap_or_default()
}

/// 가장 큰 그래픽 메모리.
pub fn largest_video_memory() -> Option<u64> {
    #[cfg(windows)]
    return win::largest_video_memory();
    #[cfg(not(windows))]
    None
}

/// 꽂혀 있는 메모리 개수.
pub fn memory_sticks() -> Option<usize> {
    #[cfg(windows)]
    return std::thread::spawn(win::memory_sticks).join().ok().flatten();
    #[cfg(not(windows))]
    None
}

/// 모니터마다 (현재 주사율, 같은 해상도에서 가능한 최고 주사율).
pub fn refresh_rates() -> Vec<(u32, u32)> {
    #[cfg(windows)]
    return win::refresh_rates();
    #[cfg(not(windows))]
    vec![]
}

#[cfg(windows)]
mod win {
    use super::*;
    use serde::Deserialize;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    use wmi::WMIConnection;

    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Cpu { name: Option<String>, number_of_cores: Option<u32>, number_of_logical_processors: Option<u32>, max_clock_speed: Option<u32> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Gpu { name: Option<String>, driver_version: Option<String>, #[serde(rename = "PNPDeviceID")] id: Option<String> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Stick { capacity: Option<u64>, configured_clock_speed: Option<u32>, #[serde(rename = "SMBIOSMemoryType")] kind: Option<u32> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Slots { memory_devices: Option<u16> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Disk { friendly_name: Option<String>, media_type: Option<u16>, bus_type: Option<u16>, size: Option<u64>, health_status: Option<u16> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Board { manufacturer: Option<String>, product: Option<String> }
    #[derive(Deserialize)]
    struct Bios { #[serde(rename = "SMBIOSBIOSVersion")] version: Option<String> }
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Os { caption: Option<String>, build_number: Option<String>, #[serde(rename = "OSArchitecture")] arch: Option<String> }

    fn ask<T: serde::de::DeserializeOwned>(c: Option<&WMIConnection>, q: &str) -> Vec<T> {
        c.and_then(|c| c.raw_query(q).ok()).unwrap_or_default()
    }

    pub fn read() -> Vec<Spec> {
        let main = WMIConnection::new().ok();
        let main = main.as_ref();
        let storage = WMIConnection::with_namespace_path(r"root\Microsoft\Windows\Storage").ok();
        let mut out = vec![];

        let cpu: Vec<Cpu> = ask(main, "SELECT Name, NumberOfCores, NumberOfLogicalProcessors, MaxClockSpeed FROM Win32_Processor");
        let c = cpu.into_iter().next();
        out.push(spec("cpu", "프로세서", c.as_ref().and_then(|c| c.name.clone()), vec![
            c.as_ref().and_then(|c| Some(format!("{}코어 {}스레드", c.number_of_cores?, c.number_of_logical_processors?))),
            c.as_ref().and_then(|c| Some(format!("기본 {:.1}GHz", c.max_clock_speed? as f64 / 1000.0))),
        ]));

        // 원격 접속 도구가 만든 가상 어댑터는 뺀다.
        let gpus: Vec<Gpu> = ask(main, "SELECT Name, DriverVersion, PNPDeviceID FROM Win32_VideoController").into_iter()
            .filter(|g: &Gpu| g.id.as_deref().is_some_and(|i| i.starts_with("PCI\\"))).collect();
        if gpus.is_empty() {
            out.push(spec("graphics-card", "그래픽", None, vec![]));
        }
        for (i, g) in gpus.iter().enumerate() {
            let vram = g.name.as_deref().and_then(video_memory).map(|b| format!("전용 메모리 {}GB", (b as f64 / (1u64 << 30) as f64).round()));
            out.push(spec("graphics-card", &numbered("그래픽", i, gpus.len()), g.name.clone(),
                vec![vram, g.driver_version.as_ref().map(|v| format!("드라이버 {v}"))]));
        }

        let sticks: Vec<Stick> = ask(main, "SELECT Capacity, ConfiguredClockSpeed, SMBIOSMemoryType FROM Win32_PhysicalMemory");
        let slots: Vec<Slots> = ask(main, "SELECT MemoryDevices FROM Win32_PhysicalMemoryArray");
        let total: u64 = sticks.iter().filter_map(|s| s.capacity).sum();
        let slots: u32 = slots.iter().filter_map(|s| s.memory_devices).map(u32::from).sum();
        out.push(spec("memory", "메모리", (total > 0).then(|| format!("{}GB", total >> 30)), vec![
            sticks.first().and_then(|s| {
                let speed = s.configured_clock_speed.filter(|&v| v > 0).map(|v| format!("{v}MT/s"));
                let kind = s.kind.and_then(memory_kind).map(String::from);
                Some([kind, speed].into_iter().flatten().collect::<Vec<_>>().join(" "))
            }),
            (slots as usize >= sticks.len() && !sticks.is_empty()).then(|| format!("슬롯 {slots}개 중 {}개 사용", sticks.len())),
        ]));

        let disks: Vec<Disk> = ask(storage.as_ref(), "SELECT FriendlyName, MediaType, BusType, Size, HealthStatus FROM MSFT_PhysicalDisk");
        if disks.is_empty() {
            out.push(spec("hard-drive", "저장장치", None, vec![]));
        }
        for (i, d) in disks.iter().enumerate() {
            let kind = match (d.bus_type, d.media_type) {
                (Some(17), _) => "NVMe SSD",
                (Some(7), _) => "USB",
                (_, Some(4)) => "SSD",
                (_, Some(3)) => "하드디스크",
                _ => "",
            };
            let health = match d.health_status {
                Some(0) => "상태 정상",
                Some(1) => "상태 주의",
                Some(2) => "상태 이상",
                _ => "상태 확인 불가",
            };
            out.push(spec("hard-drive", &numbered("저장장치", i, disks.len()), d.friendly_name.clone(),
                vec![Some(format!("{kind} {}", d.size.map(marketing_size).unwrap_or_default()).trim().into()), Some(health.into())]));
        }

        let board: Vec<Board> = ask(main, "SELECT Manufacturer, Product FROM Win32_BaseBoard");
        let bios: Vec<Bios> = ask(main, "SELECT SMBIOSBIOSVersion FROM Win32_BIOS");
        out.push(spec("circuitry", "메인보드",
            board.into_iter().next().map(|b| format!("{} {}", b.manufacturer.unwrap_or_default(), b.product.unwrap_or_default())),
            vec![bios.into_iter().next().and_then(|b| b.version).map(|v| format!("BIOS {v}"))]));

        let screens = screens();
        if screens.is_empty() {
            out.push(spec("monitor", "모니터", None, vec![]));
        }
        for (i, (w, h, hz)) in screens.iter().enumerate() {
            out.push(spec("monitor", &numbered("모니터", i, screens.len()), Some(format!("{w} x {h}")), vec![(*hz > 1).then(|| format!("{hz}Hz"))]));
        }

        let os: Vec<Os> = ask(main, "SELECT Caption, BuildNumber, OSArchitecture FROM Win32_OperatingSystem");
        let os = os.into_iter().next();
        let version = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", KEY_READ).ok()
            .and_then(|k| k.get_value::<String, _>("DisplayVersion").ok());
        out.push(spec("windows-logo", "Windows", os.as_ref().and_then(|o| o.caption.as_ref()).map(|c| c.replace("Microsoft ", "")), vec![
            version,
            os.as_ref().and_then(|o| o.build_number.as_ref()).map(|b| format!("빌드 {b}")),
            os.as_ref().and_then(|o| o.arch.as_ref()).map(|a| a.replace("-bit", "비트")),
        ]));
        out
    }

    /// WMI의 그래픽 메모리 값은 4GB에서 잘려서 드라이버가 적어 둔 값을 읽는다.
    fn video_memory(name: &str) -> Option<u64> {
        let class = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}", KEY_READ).ok()?;
        class.enum_keys().flatten().find_map(|k| {
            let a = class.open_subkey_with_flags(k, KEY_READ).ok()?;
            let desc: String = a.get_value("DriverDesc").ok()?;
            (desc == name).then(|| a.get_value::<u64, _>("HardwareInformation.qwMemorySize").ok()).flatten()
        }).filter(|&b| b >= 1 << 30)
    }

    pub fn largest_video_memory() -> Option<u64> {
        let class = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}", KEY_READ).ok()?;
        class.enum_keys().flatten().filter_map(|k| class.open_subkey_with_flags(k, KEY_READ).ok()?.get_value::<u64, _>("HardwareInformation.qwMemorySize").ok()).max().filter(|&b| b >= 1 << 30)
    }

    pub fn memory_sticks() -> Option<usize> {
        let c = WMIConnection::new().ok()?;
        let v: Vec<Stick> = ask(Some(&c), "SELECT Capacity, ConfiguredClockSpeed, SMBIOSMemoryType FROM Win32_PhysicalMemory");
        (!v.is_empty()).then_some(v.len())
    }

    pub fn refresh_rates() -> Vec<(u32, u32)> {
        modes().into_iter().map(|m| (m.2, m.3)).collect()
    }

    fn screens() -> Vec<(u32, u32, u32)> {
        modes().into_iter().map(|m| (m.0, m.1, m.2)).collect()
    }

    /// (가로, 세로, 주사율, 같은 해상도의 최고 주사율)
    fn modes() -> Vec<(u32, u32, u32, u32)> {
        use windows_sys::Win32::Graphics::Gdi::*;
        let mut out = vec![];
        for i in 0.. {
            // SAFETY: 두 구조체 모두 0으로 채운 상태가 유효하고, 호출 전에 크기를 적는다.
            unsafe {
                let mut d: DISPLAY_DEVICEW = std::mem::zeroed();
                d.cb = std::mem::size_of::<DISPLAY_DEVICEW>() as u32;
                if EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) == 0 {
                    break;
                }
                if d.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP == 0 {
                    continue;
                }
                let mut m: DEVMODEW = std::mem::zeroed();
                m.dmSize = std::mem::size_of::<DEVMODEW>() as u16;
                if EnumDisplaySettingsW(d.DeviceName.as_ptr(), ENUM_CURRENT_SETTINGS, &mut m) != 0 {
                    let (w, h, hz) = (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency);
                    let (mut best, mut n) = (hz, 0);
                    while EnumDisplaySettingsW(d.DeviceName.as_ptr(), n, &mut m) != 0 {
                        if (m.dmPelsWidth, m.dmPelsHeight) == (w, h) {
                            best = best.max(m.dmDisplayFrequency);
                        }
                        n += 1;
                    }
                    out.push((w, h, hz, best));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_values_stay_unknown() {
        assert_eq!(spec("cpu", "x", Some("  ".into()), vec![]).value, None);
        assert_eq!(spec("cpu", "x", Some("AMD  Ryzen 7 ".into()), vec![None, Some("a".into()), Some("b".into())]).detail, "a, b");
    }
    #[test]
    fn disk_sizes_match_the_box() {
        assert_eq!(marketing_size(512_110_190_592), "512GB");
        assert_eq!(marketing_size(1_000_204_886_016), "1TB");
        assert_eq!(marketing_size(4_000_787_030_016), "4TB");
    }
    #[test]
    fn always_lists_every_part() {
        let s = read();
        for l in ["프로세서", "그래픽", "메모리", "저장장치", "메인보드", "모니터", "Windows"] {
            assert!(s.iter().any(|x| x.label.starts_with(l)), "{l}");
        }
    }
}

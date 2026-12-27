//! Windows를 켤 때 같이 실행되는 프로그램 목록. 읽기만 하고, 끄는 일은 Windows 설정에서 한다.

use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Startup {
    pub name: String,
    pub on: bool,
}

/// StartupApproved 값의 첫 바이트가 홀수면 꺼진 항목이다. 값이 없으면 켜진 항목이다.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_on(flag: Option<u8>) -> bool {
    flag.is_none_or(|b| b & 1 == 0)
}

#[cfg(not(windows))]
pub fn list() -> Vec<Startup> {
    vec![]
}

#[cfg(windows)]
pub fn list() -> Vec<Startup> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;
    let (user, machine) = (RegKey::predef(HKEY_CURRENT_USER), RegKey::predef(HKEY_LOCAL_MACHINE));
    let open = |k: &RegKey, p: &str| k.open_subkey_with_flags(p, KEY_READ).ok();
    const CV: &str = r"Software\Microsoft\Windows\CurrentVersion";
    let mut out: Vec<Startup> = vec![];
    let mut add = |name: String, on: bool| {
        match out.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&name)) {
            Some(x) => x.on |= on,
            None => out.push(Startup { name, on }),
        }
    };
    let flag = |hive: &RegKey, kind: &str, name: &str| {
        open(hive, &format!(r"{CV}\Explorer\StartupApproved\{kind}")).and_then(|k| k.get_raw_value(name).ok()).and_then(|v| v.bytes.first().copied())
    };
    for (hive, path, kind) in [
        (&user, format!(r"{CV}\Run"), "Run"),
        (&machine, format!(r"{CV}\Run"), "Run"),
        (&machine, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run".into(), "Run32"),
    ] {
        for (name, value) in open(hive, &path).iter().flat_map(|k| k.enum_values().flatten()) {
            let cmd = value.to_string();
            let label = crate::perf::exe_of(&cmd).and_then(|p| crate::perf::description(&p)).unwrap_or_else(|| name.clone());
            if !name.is_empty() {
                add(label, is_on(flag(hive, kind, &name)));
            }
        }
    }
    let folders = [(&user, std::env::var_os("APPDATA")), (&machine, std::env::var_os("ProgramData"))];
    for (hive, base) in folders {
        let Some(base) = base else { continue };
        let dir = std::path::Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        for e in crate::fsx::list(&dir).unwrap_or_default() {
            if !e.dir && !e.name.eq_ignore_ascii_case("desktop.ini") {
                let on = is_on(flag(hive, "StartupFolder", &e.name));
                add(e.name.trim_end_matches(".lnk").to_string(), on);
            }
        }
    }
    // Microsoft Store 앱은 상태가 다른 곳에 있다. 2와 4가 켜짐.
    let base = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";
    for (pkg, k) in open(&user, base).iter().flat_map(|k| k.enum_keys().flatten().filter_map(|n| Some((n.clone(), open(k, &n)?)))) {
        let states: Vec<u32> = k.enum_keys().flatten().filter_map(|t| open(&k, &t)?.get_value("State").ok()).collect();
        if !states.is_empty() {
            let name = pkg.split('_').next().unwrap_or(&pkg);
            add(name.rsplit('.').next().unwrap_or(name).to_string(), states.iter().any(|s| *s == 2 || *s == 4));
        }
    }
    out.sort_by(|a, b| b.on.cmp(&a.on).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

#[cfg(test)]
#[test]
fn approved_flag() {
    assert!(is_on(None) && is_on(Some(2)) && is_on(Some(6)));
    assert!(!is_on(Some(3)) && !is_on(Some(7)));
}

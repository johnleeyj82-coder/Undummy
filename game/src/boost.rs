//! 게임 모드. 바꾸기 전 상태를 파일에 적어 두고, 게임이 끝나거나 앱이 비정상 종료돼도 되돌린다.
//! 게임과 안티치트는 건드리지 않고 어떤 프로그램도 끄지 않는다.

use crate::Settings;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use undummy_core::perf::{game_name, Running};

/// Windows 고성능 전원 계획.
pub const FAST: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;

/// 바꾸는 동작은 이 네 가지뿐이다.
pub trait Os: Send {
    fn plan(&self) -> Option<u128>;
    fn set_plan(&self, plan: u128) -> bool;
    /// 우선순위를 낮추고 원래 값을 돌려준다. 이미 낮거나 바꿀 수 없으면 None.
    /// `inherited`면 낮춰 둔 프로그램이 새로 띄운 것이라, 물려받은 낮은 값 대신 보통을 원래 값으로 본다.
    fn lower(&self, p: &Running, inherited: bool) -> Option<u32>;
    fn raise(&self, pid: u32, created: i64, class: u32);
    /// 전원 계획을 바꾸면 오히려 느려지는 프로세서인지.
    fn keeps_plan(&self) -> bool;
}

pub fn anticheat(exe: &str) -> bool {
    ["beservice", "battleye", "easyanticheat", "vgc", "vgtray", "xigncode", "faceit"].iter().any(|p| exe.starts_with(p))
}

/// 게임, 안티치트, 음성 채팅, 녹화, Windows, 이 앱은 우선순위를 바꾸지 않는다.
pub fn hands_off(exe: &str) -> bool {
    const NAMES: [&str; 32] = ["undummy.exe", "msedgewebview2.exe", "presentmon.exe", "discord.exe", "ts3client_win64.exe", "teamspeak.exe", "mumble.exe", "obs64.exe", "obs32.exe",
        "nvcontainer.exe", "nvidia overlay.exe", "nvidia share.exe", "radeonsoftware.exe", "amdrsserv.exe", "medal.exe", "audiodg.exe", "explorer.exe", "dwm.exe",
        "svchost.exe", "csrss.exe", "winlogon.exe", "services.exe", "lsass.exe", "wininit.exe", "smss.exe", "system", "registry", "memory compression",
        "msmpeng.exe", "steam.exe", "bsglauncher.exe", "voicemeeter.exe"];
    exe.is_empty() || game_name(exe).is_some() || NAMES.contains(&exe) || anticheat(exe)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Changed {
    /// 원래 전원 계획. u128은 JSON에서 잘리므로 글자로 적는다.
    plan: Option<String>,
    /// (pid, 시작 시각, 원래 우선순위, exe)
    lowered: Vec<(u32, String, u32, String)>,
}

pub struct Boost {
    os: Box<dyn Os>,
    file: PathBuf,
    now: Changed,
    /// 적용 중인 설정과 적용을 시작한 시각.
    on: Option<(Settings, i64)>,
}

/// Windows 프로세스 시작 시각과 같은 단위(1601년부터 100나노초).
fn filetime() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_nanos() / 100) as i64 + 116_444_736_000_000_000)
}

impl Boost {
    /// 지난번에 되돌리지 못한 변경이 남아 있으면 먼저 되돌린다.
    pub fn new(os: Box<dyn Os>, file: PathBuf) -> Boost {
        let now = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let mut b = Boost { os, file, now, on: None };
        b.revert();
        b
    }

    /// 게임 중에 몇 초마다 부른다. 새로 켜진 프로그램도 양보하게 한다.
    pub fn apply(&mut self, s: &Settings, game: &str, list: &[Running]) {
        // 게임 중에 설정을 바꾸면 되돌린 뒤 새 설정으로 다시 적용한다.
        if self.on.as_ref().is_some_and(|o| o.0 != *s) {
            self.revert();
        }
        if self.on.is_none() {
            self.on = Some((s.clone(), filetime()));
            // 전원 계획은 게임을 시작할 때 한 번만 바꾼다. 게임 중에 사용자가 바꾸면 그대로 둔다.
            if let Some(old) = self.os.plan().filter(|&p| s.power && p != FAST && !self.os.keeps_plan()) {
                self.now.plan = Some(format!("{old:032x}"));
                if !(self.save() && self.os.set_plan(FAST)) {
                    self.now.plan = None;
                    self.save();
                }
            }
        }
        let since = self.on.as_ref().map_or(i64::MAX, |o| o.1);
        for p in list {
            let known = self.now.lowered.iter().any(|l| l.0 == p.pid && l.1 == p.created.to_string());
            if known || p.exe == game || hands_off(&p.exe) || !s.polite.iter().any(|x| x.exe == p.exe) {
                continue;
            }
            let inherited = p.created >= since && self.now.lowered.iter().any(|l| l.3 == p.exe);
            if let Some(old) = self.os.lower(p, inherited) {
                self.now.lowered.push((p.pid, p.created.to_string(), old, p.exe.clone()));
                if !self.save() {
                    self.os.raise(p.pid, p.created, old);
                    self.now.lowered.pop();
                }
            }
        }
    }

    pub fn revert(&mut self) {
        if let Some(old) = self.now.plan.take().and_then(|p| u128::from_str_radix(&p, 16).ok()) {
            if self.os.plan() == Some(FAST) {
                self.os.set_plan(old);
            }
        }
        for (pid, created, class, _) in std::mem::take(&mut self.now.lowered) {
            if let Ok(created) = created.parse() {
                self.os.raise(pid, created, class);
            }
        }
        self.on = None;
        let _ = std::fs::remove_file(&self.file);
    }

    /// 지금 바꿔 둔 것. (전원 계획, 양보 중인 프로그램 exe)
    pub fn active(&self) -> (bool, Vec<String>) {
        let mut v: Vec<String> = self.now.lowered.iter().map(|l| l.3.clone()).collect();
        v.sort();
        v.dedup();
        (self.now.plan.is_some(), v)
    }

    fn save(&self) -> bool {
        serde_json::to_vec(&self.now).is_ok_and(|b| std::fs::write(&self.file, b).is_ok())
    }
}

impl Drop for Boost {
    fn drop(&mut self) {
        self.revert();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Polite;
    use std::collections::BTreeMap;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<(u128, BTreeMap<u32, u32>, bool)>>);
    impl Os for Fake {
        fn plan(&self) -> Option<u128> { Some(self.0.lock().unwrap().0) }
        fn set_plan(&self, p: u128) -> bool { self.0.lock().unwrap().0 = p; true }
        fn lower(&self, p: &Running, _: bool) -> Option<u32> { self.0.lock().unwrap().1.insert(p.pid, 64).or(Some(32)) }
        fn raise(&self, pid: u32, _: i64, class: u32) { self.0.lock().unwrap().1.insert(pid, class); }
        fn keeps_plan(&self) -> bool { self.0.lock().unwrap().2 }
    }
    fn run(pid: u32, exe: &str) -> Running {
        Running { pid, created: 7, exe: exe.into() }
    }
    fn settings() -> Settings {
        let polite = ["chrome.exe", "discord.exe", "beservice.exe", "escapefromtarkov.exe"].map(|e| Polite { exe: e.into(), name: e.into() });
        Settings { power: true, polite: polite.into(), ..Settings::default() }
    }

    #[test]
    fn changes_only_what_was_allowed_and_puts_it_back() {
        let d = tempfile::tempdir().unwrap();
        let os = Fake::default();
        os.0.lock().unwrap().0 = 5;
        let mut b = Boost::new(Box::new(os.clone()), d.path().join("b.json"));
        let list = [run(1, "chrome.exe"), run(2, "discord.exe"), run(3, "beservice.exe"), run(4, "escapefromtarkov.exe"), run(5, "whale.exe")];
        b.apply(&settings(), "escapefromtarkov.exe", &list);
        assert_eq!(*os.0.lock().unwrap(), (FAST, BTreeMap::from([(1, 64)]), false));
        assert_eq!(b.active(), (true, vec!["chrome.exe".into()]));
        // 게임 중에 고른 프로그램을 빼면 바로 돌아온다.
        b.apply(&Settings { polite: vec![], ..settings() }, "escapefromtarkov.exe", &list);
        assert_eq!(*os.0.lock().unwrap(), (FAST, BTreeMap::from([(1, 32)]), false));
        b.revert();
        assert_eq!(*os.0.lock().unwrap(), (5, BTreeMap::from([(1, 32)]), false));
        assert!(!d.path().join("b.json").exists());
    }

    #[test]
    fn a_crash_is_undone_at_the_next_start() {
        let d = tempfile::tempdir().unwrap();
        let os = Fake::default();
        os.0.lock().unwrap().0 = 5;
        let mut b = Boost::new(Box::new(os.clone()), d.path().join("b.json"));
        b.apply(&settings(), "x.exe", &[run(1, "chrome.exe")]);
        std::mem::forget(b);
        let _b = Boost::new(Box::new(os.clone()), d.path().join("b.json"));
        assert_eq!(*os.0.lock().unwrap(), (5, BTreeMap::from([(1, 32)]), false));
    }

    #[test]
    fn a_plan_the_user_picked_during_the_game_stays() {
        let d = tempfile::tempdir().unwrap();
        let os = Fake::default();
        let mut b = Boost::new(Box::new(os.clone()), d.path().join("b.json"));
        b.apply(&settings(), "x.exe", &[]);
        os.0.lock().unwrap().0 = 9;
        b.apply(&settings(), "x.exe", &[]);
        b.revert();
        assert_eq!(os.0.lock().unwrap().0, 9);
        os.0.lock().unwrap().2 = true;
        b.apply(&settings(), "x.exe", &[]);
        assert_eq!(os.0.lock().unwrap().0, 9);
    }
}

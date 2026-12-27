//! 무엇을 정리 후보로 볼지 정하는 규칙과, 화면에 보여 줄 설명.

use crate::env::Env;
use crate::model::{Finding, Grade};
use std::path::{Path, PathBuf};

pub const DAY: i64 = 86_400;
pub const YEAR: i64 = 365 * DAY;
pub const MB: u64 = 1 << 20;
pub const LARGE: u64 = 500 * MB;
pub const UNUSED: u64 = 50 * MB;
pub const DUP: u64 = 5 * MB;
pub const INSTALLER: u64 = 5 * MB;

/// 위치가 정해져 있는 캐시.
pub struct Cache {
    pub id: &'static str,
    pub grade: Grade,
    pub icon: &'static str,
    pub title: &'static str,
    pub what: &'static str,
    pub why: &'static str,
    pub effect: &'static str,
    pub roots: Vec<PathBuf>,
    /// 이 날짜보다 오래된 파일만 센다.
    pub min_age: i64,
}

fn glob_dirs(parent: &Path, prefixes: &[&str], tails: &[&str]) -> Vec<PathBuf> {
    let mut out = vec![];
    for e in crate::fsx::list(parent).unwrap_or_default() {
        if e.dir && !e.link && prefixes.iter().any(|p| e.name.starts_with(p)) {
            for t in tails {
                out.push(t.split('/').fold(parent.join(&e.name), |p, s| p.join(s)));
            }
        }
    }
    out
}

pub fn caches(e: &Env) -> Vec<Cache> {
    let at = |base: &Path, p: &str| p.split('/').fold(base.to_path_buf(), |a, s| a.join(s));
    let l = |p: &str| at(&e.local, p);
    let r = |p: &str| at(&e.roaming, p);
    let h = |p: &str| at(&e.home, p);

    let mut browsers = vec![];
    for data in [
        "Google/Chrome/User Data",
        "Microsoft/Edge/User Data",
        "Naver/Naver Whale/User Data",
        "BraveSoftware/Brave-Browser/User Data",
    ] {
        browsers.extend(glob_dirs(&l(data), &["Default", "Profile "], &["Cache", "Code Cache", "GPUCache"]));
    }
    browsers.extend(glob_dirs(&l("Mozilla/Firefox/Profiles"), &[""], &["cache2"]));

    let mut apps = vec![];
    for app in ["discord", "Slack", "Notion", "Code", "Figma"] {
        for c in ["Cache", "Code Cache", "GPUCache", "CachedData", "CachedExtensionVSIXs"] {
            apps.push(r(app).join(c));
        }
    }
    apps.extend(["NVIDIA/DXCache", "NVIDIA/GLCache", "AMD/DxCache", "AMD/DxcCache", "AMD/GLCache", "D3DSCache"].map(l));

    let c = |id, grade, icon, title, what, why, effect, roots, min_age| Cache { id, grade, icon, title, what, why, effect, roots, min_age };
    use Grade::*;
    vec![
        c("temp", Safe, "clock-countdown", "임시 파일", "프로그램이 잠깐 쓰려고 만든 파일입니다. 3일 넘게 그대로인 것만 골랐습니다.",
          "프로그램이 끝날 때 지우지 않고 남겨 두면 계속 쌓입니다.", "지워도 프로그램과 설정은 그대로입니다.", vec![l("Temp")], 3 * DAY),
        c("browser", Safe, "browser", "브라우저 캐시", "웹사이트를 빨리 열려고 저장한 이미지와 파일입니다.",
          "인터넷을 쓸수록 자동으로 쌓입니다.", "로그인, 방문 기록, 비밀번호는 그대로입니다. 처음 여는 사이트가 잠깐 느릴 수 있습니다.", browsers, 0),
        c("appcache", Safe, "app-window", "앱과 그래픽 캐시", "앱과 그래픽 드라이버가 화면을 빨리 띄우려고 저장한 파일입니다.",
          "앱을 쓸수록 자동으로 쌓입니다.", "앱이 다시 만듭니다. 다음 실행이 한 번 느릴 수 있습니다.", apps, 0),
        c("crash", Safe, "bug", "오류 보고서", "프로그램이 멈췄을 때 저장된 기록입니다.",
          "문제를 분석하려고 Windows가 남깁니다.", "컴퓨터 사용에는 영향이 없습니다.",
          vec![l("CrashDumps"), l("Microsoft/Windows/WER/ReportArchive"), l("Microsoft/Windows/WER/ReportQueue")], 0),
        c("devcache", Check, "package", "개발 도구 다운로드 캐시", "npm, pip, NuGet, Gradle, Cargo가 내려받은 패키지 사본입니다.",
          "프로젝트를 만들거나 빌드할 때마다 쌓입니다.", "내 코드는 그대로입니다. 다음 빌드 때 다시 내려받아서 시간이 걸립니다.",
          vec![l("npm-cache/_cacache"), l("Yarn/Cache"), l("pip/cache"), h(".nuget/packages"), l("NuGet/v3-cache"),
               h(".gradle/caches"), h(".cargo/registry/cache"), l("go-build")], 0),
        c("unity", Check, "cube", "Unity 패키지 캐시", "Unity가 내려받은 패키지와 에셋 원본입니다.",
          "프로젝트에 패키지를 추가할 때마다 쌓입니다.", "프로젝트는 그대로입니다. 다음에 열 때 다시 내려받습니다.", vec![l("Unity/cache")], 0),
        c("browsersdev", Check, "browsers", "테스트용 브라우저", "자동화 도구 Playwright가 따로 받은 브라우저입니다.",
          "도구를 업데이트할 때 예전 버전이 남기도 합니다.", "평소 쓰는 브라우저와는 상관없습니다. 다시 쓰려면 playwright install이 필요합니다.", vec![l("ms-playwright")], 0),
        c("aimodel", Check, "brain", "내려받은 AI 모델", "Hugging Face에서 받은 모델 파일입니다.",
          "AI 도구를 실행할 때 자동으로 내려받습니다.", "다시 쓰려면 새로 받아야 합니다. 큰 모델은 오래 걸립니다.", vec![h(".cache/huggingface/hub")], 0),
        c("davinci", Check, "film-strip", "DaVinci Resolve 렌더 캐시", "편집 화면을 부드럽게 재생하려고 만든 영상입니다.",
          "편집할 때마다 자동으로 만들어집니다.", "프로젝트와 원본은 그대로입니다. 다시 렌더링하는 시간이 걸립니다.",
          vec![h("Videos/CacheClip"), h("DaVinci Resolve Media/CacheClip")], 0),
        c("adobe", Check, "film-strip", "Adobe 미디어 캐시", "Premiere와 After Effects가 만든 미리보기입니다.",
          "영상 파일을 불러올 때마다 쌓입니다.", "프로젝트는 그대로입니다. 다시 열 때 새로 만듭니다.",
          vec![r("Adobe/Common/Media Cache Files"), r("Adobe/Common/Media Cache")], 0),
    ]
}

/// 앱이 건드리지 않고 크기만 알려 줄 항목.
pub fn keeps(e: &Env) -> Vec<(Finding, Vec<PathBuf>)> {
    let at = |base: &Path, p: &str| p.split('/').fold(base.to_path_buf(), |a, s| a.join(s));
    let f = |id: &str, icon, title: &str, what: &str, why: &str, effect: &str| {
        let mut f = finding(id, Grade::Keep, icon, title, what, why, effect);
        f.counted = false;
        f
    };
    let mut vm = vec![];
    for base in ["Packages", "wsl", "Docker/wsl"] {
        for x in crate::fsx::list(&at(&e.local, base)).unwrap_or_default() {
            if x.dir && !x.link {
                let d = at(&e.local, base).join(&x.name);
                vm.push(d.join("ext4.vhdx"));
                vm.push(d.join("docker_data.vhdx"));
                vm.push(d.join("LocalState").join("ext4.vhdx"));
            }
        }
    }
    vec![
        (f("winold", "windows-logo", "이전 Windows 버전", "Windows를 업데이트하기 전 버전의 사본입니다.",
           "문제가 생기면 되돌리려고 Windows가 보관합니다.", "직접 지우지 마십시오. Windows 설정의 저장소, 임시 파일에서 지울 수 있습니다."),
         vec![e.system_root.join("Windows.old")]),
        (f("hiber", "moon", "최대 절전 모드 파일", "컴퓨터를 끌 때 메모리 내용을 저장하는 파일입니다.",
           "최대 절전 모드와 빠른 시작에 필요합니다.", "직접 지우지 마십시오. 최대 절전 모드를 끄면 Windows가 없앱니다."),
         vec![e.system_root.join("hiberfil.sys")]),
        (f("pagefile", "memory", "가상 메모리 파일", "메모리가 부족할 때 Windows가 대신 쓰는 공간입니다.",
           "Windows가 크기를 알아서 조절합니다.", "지우면 컴퓨터가 불안정해질 수 있습니다."),
         vec![e.system_root.join("pagefile.sys"), e.system_root.join("swapfile.sys")]),
        (f("vm", "hard-drives", "WSL과 Docker 가상 디스크", "리눅스와 Docker 데이터가 통째로 들어 있는 파일입니다.",
           "안에서 파일을 지워도 이 크기는 저절로 줄지 않습니다.", "파일을 직접 지우면 안의 데이터가 모두 사라집니다. Docker 앱에서 안 쓰는 이미지를 지우는 것이 안전합니다."), vm),
        (f("phone", "device-mobile", "iPhone, iPad 백업", "컴퓨터에 저장한 기기 백업입니다.",
           "기기를 연결해 백업할 때 만들어집니다.", "Apple 기기 앱이나 iTunes에서 오래된 백업을 골라 지울 수 있습니다."),
         vec![at(&e.roaming, "Apple Computer/MobileSync/Backup"), at(&e.home, "Apple/MobileSync/Backup")]),
    ]
}

pub fn finding(id: &str, grade: Grade, icon: &'static str, title: &str, what: &str, why: &str, effect: &str) -> Finding {
    Finding {
        id: id.into(), grade, icon, title: title.into(), what: what.into(), why: why.into(), effect: effect.into(),
        size: 0, count: 0, counted: true, guess: false, items: vec![],
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Video,
    Photo,
    Sound,
    Document,
    Archive,
    Installer,
}

pub fn ext(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

pub fn kind(name: &str) -> Option<Kind> {
    Some(match ext(name).as_str() {
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mts" | "m2ts" | "mpg" | "mpeg" | "mxf" | "braw" => Kind::Video,
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "tif" | "tiff" | "heic" | "webp" | "psd" | "raw" | "cr2" | "cr3" | "nef" | "arw" | "dng" => Kind::Photo,
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "wma" | "aif" | "aiff" => Kind::Sound,
        "pdf" | "hwp" | "hwpx" | "doc" | "docx" | "ppt" | "pptx" | "xls" | "xlsx" | "csv" | "txt" | "epub" => Kind::Document,
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "alz" | "egg" => Kind::Archive,
        "exe" | "msi" | "msix" | "msixbundle" | "appx" | "appxbundle" | "iso" | "img" => Kind::Installer,
        _ => return None,
    })
}

/// 안의 파일을 하나씩 지우면 프로그램이나 게임이 망가질 수 있는 폴더.
pub fn not_personal(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with('$') || matches!(n.as_str(),
        "windows" | "program files" | "program files (x86)" | "programdata" | "system volume information" | "recovery"
        | "perflogs" | "windows.old" | "appdata" | "msocache" | "steamlibrary" | "steam" | "epic games" | "xboxgames"
        | "windowsapps" | "riot games" | "games" | "curseforge" | "saved games" | "node_modules" | "onedrivetemp"
        | "wpsystem" | "wudownloadcache" | "nvidia" | "amd" | "intel" | "xampp" | "anaconda3" | "miniconda3")
}

/// 이런 항목이 있으면 개발 프로젝트나 설치된 프로그램의 폴더로 본다.
pub fn project_marker(name: &str) -> bool {
    let n = name.to_lowercase();
    matches!(n.as_str(), ".git" | "package.json" | "projectsettings" | "node_modules" | "cargo.toml" | "go.mod" | "pom.xml"
        | "build.gradle" | "pyvenv.cfg" | "unins000.exe" | "uninstall.exe")
        || n.ends_with(".sln") || n.ends_with(".uproject") || n.ends_with(".dll")
}

/// AppData에서 앱 잔여 파일로 의심하지 않을 폴더.
pub fn shared_app_dir(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with("microsoft") || n.starts_with("windows") || matches!(n.as_str(),
        "packages" | "programs" | "temp" | "google" | "mozilla" | "adobe" | "apple" | "apple computer" | "nvidia" | "nvidia corporation"
        | "amd" | "intel" | "d3dscache" | "crashdumps" | "npm" | "npm-cache" | "yarn" | "pip" | "nuget" | "go-build" | "ms-playwright"
        | "unity" | "docker" | "wsl" | "comms" | "connecteddevicesplatform" | "publishers" | "placeholdertilelogofolder"
        | "virtualstore" | "history" | "application data" | "temporary internet files" | "package cache" | "squirreltemp" | "undummy")
}

/// 폴더 이름이 설치된 프로그램 이름이나 게시자와 이어지는지.
pub fn matches_installed(dir: &str, installed: &[String]) -> bool {
    let squash = |s: &str| s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>();
    let d = squash(dir);
    if d.chars().count() < 3 {
        return true; // 이름이 너무 짧으면 판단하지 않는다.
    }
    installed.iter().any(|i| {
        let s = squash(i);
        s.contains(&d) || (s.chars().count() >= 4 && d.contains(&s))
            || i.split(|c: char| !c.is_alphanumeric()).any(|w| w.chars().count() >= 4 && d.contains(&w.to_lowercase()))
    })
}

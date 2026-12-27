//! 버벅임을 찾고 그 순간의 컴퓨터 상태에서 원인을 고른다.

use serde::{Deserialize, Serialize};
use undummy_core::perf::App;

/// 1초마다 잰 값.
#[derive(Clone, Debug, Default)]
pub struct Tick {
    /// 게임을 켠 뒤 지난 초.
    pub t: u32,
    /// 게임 창이 맨 앞에 있었는지.
    pub front: bool,
    pub cpu: Option<f32>,
    pub gpu: Option<f32>,
    pub disk: Option<f32>,
    pub mem: Option<(u64, u64)>,
    pub paging: Option<f32>,
    pub vram: Option<u64>,
    pub clock: Option<f32>,
    pub temp: Option<u32>,
    /// 게임이 아닌 프로그램 가운데 많이 쓴 것.
    pub others: Vec<App>,
    pub game_io: u64,
    /// 이 1초 동안의 프레임 (걸린 시간 ms, 그 가운데 그래픽카드가 일한 시간 ms).
    pub frames: Vec<(f32, f32)>,
}

impl Tick {
    fn median(&self) -> Option<f32> {
        middle(self.frames.iter().map(|f| f.0).collect())
    }
    fn worst(&self) -> Option<(f32, f32)> {
        self.frames.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0))
    }
    fn free(&self) -> Option<f32> {
        self.mem.filter(|m| m.1 > 0).map(|(u, t)| (t.saturating_sub(u)) as f32 / t as f32 * 100.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cause {
    Memory,
    Vram,
    Heat,
    OtherDisk,
    OtherCpu,
    Loading,
    Cpu,
    Gpu,
    /// 컴퓨터 쪽 수치는 평소와 같았다.
    Inside,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stutter {
    pub t: u32,
    /// 멈춘 시간. 프레임을 재지 않았으면 None.
    pub ms: Option<f32>,
    pub cause: Cause,
    /// 다른 프로그램이 원인이면 그 이름.
    pub who: Option<String>,
    /// Windows나 안티치트면 끄라고 안내하지 않는다.
    #[serde(default)]
    pub system: bool,
}

fn middle(mut v: Vec<f32>) -> Option<f32> {
    if v.is_empty() {
        return None;
    }
    let m = v.len() / 2;
    Some(*v.select_nth_unstable_by(m, f32::total_cmp).1)
}

/// 화면 전환이나 맵 불러오기로 보는 길이.
const LOADING_MS: f32 = 3000.0;
/// 게임을 켜거나 창으로 돌아온 직후에는 세지 않는다.
const SETTLE: usize = 5;

/// 마지막 1초에 버벅임이 있었는지. `past`는 오래된 것부터 최대 60초.
pub fn detect(past: &[Tick], vram_total: Option<u64>) -> Option<Stutter> {
    let (now, before) = past.split_last()?;
    if before.len() < 15 || !past[past.len() - SETTLE..].iter().all(|t| t.front) {
        return None;
    }
    let found = attribute(now, before, vram_total);
    if let Some((ms, _)) = now.worst() {
        let usual = middle(before.iter().rev().take(10).filter_map(Tick::median).collect())?;
        // 평소보다 2.5배 넘게 늘어지고 눈에 띌 만큼 길어야 버벅임이다.
        if ms < (usual * 2.5).max(40.0) || ms >= LOADING_MS {
            return None;
        }
        let (cause, by) = found.unwrap_or((Cause::Inside, None));
        return Some(Stutter { t: now.t, ms: Some(ms), cause, system: by.is_some_and(|a| a.system), who: by.map(|a| a.name.clone()) });
    }
    // 프레임을 못 재면 그래픽카드가 갑자기 놀고, 뚜렷한 이유도 있을 때만 센다.
    let usual = middle(before.iter().rev().take(20).filter_map(|t| t.gpu).collect())?;
    if usual < 40.0 || now.gpu? > usual * 0.5 {
        return None;
    }
    let (cause, by) = found.filter(|(c, _)| !matches!(c, Cause::Gpu | Cause::Loading | Cause::Vram))?;
    Some(Stutter { t: now.t, ms: None, cause, system: by.is_some_and(|a| a.system), who: by.map(|a| a.name.clone()) })
}

/// 앞뒤 1초를 함께 보고, 근거가 뚜렷한 것부터 고른다.
fn attribute<'a>(now: &'a Tick, before: &'a [Tick], vram_total: Option<u64>) -> Option<(Cause, Option<&'a App>)> {
    let prev = before.last()?;
    let both = [prev, now];
    let peak = |f: &dyn Fn(&Tick) -> Option<f32>| both.iter().filter_map(|t| f(t)).reduce(f32::max);
    let usual = |f: &dyn Fn(&Tick) -> Option<f32>| middle(before.iter().filter_map(f).collect());

    let paging = peak(&|t| t.paging).unwrap_or(0.0);
    let free = both.iter().filter_map(|t| t.free()).reduce(f32::min).unwrap_or(100.0);
    if free < 12.0 && paging > (usual(&|t| t.paging).unwrap_or(0.0) * 3.0).max(800.0) {
        return Some((Cause::Memory, None));
    }
    if let (Some(used), Some(total)) = (now.vram, vram_total) {
        if used as f64 > total as f64 * 0.95 {
            return Some((Cause::Vram, None));
        }
    }
    if let (Some(c), Some(u)) = (now.clock, usual(&|t| t.clock)) {
        if c < u * 0.7 && now.cpu.unwrap_or(0.0) > 30.0 || now.temp.is_some_and(|t| t >= 88) {
            return Some((Cause::Heat, None));
        }
    }
    let jump = |key: fn(&App) -> f64, least: f64| {
        both.iter().flat_map(|t| &t.others).filter(|a| {
            let old = middle(before.iter().map(|t| t.others.iter().find(|o| o.exe == a.exe).map_or(0.0, |o| key(o) as f32)).collect()).unwrap_or(0.0);
            key(a) >= least && key(a) >= f64::from(old) * 2.5
        }).max_by(|a, b| key(a).total_cmp(&key(b)))
    };
    if peak(&|t| t.disk).unwrap_or(0.0) >= 85.0 {
        if let Some(n) = jump(|a| a.io as f64, 20e6) {
            return Some((Cause::OtherDisk, Some(n)));
        }
    }
    if let Some(n) = jump(|a| f64::from(a.cpu), 12.0) {
        return Some((Cause::OtherCpu, Some(n)));
    }
    if now.cpu.unwrap_or(0.0) >= 92.0 {
        return Some((Cause::Cpu, None));
    }
    if both.iter().any(|t| t.game_io > 40_000_000) {
        return Some((Cause::Loading, None));
    }
    if let Some((ms, gpu)) = now.worst() {
        if gpu >= ms * 0.85 {
            return Some((Cause::Gpu, None));
        }
    }
    None
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: u64,
    pub exe: String,
    pub name: String,
    pub at: i64,
    pub secs: u32,
    /// 프레임을 직접 쟀는지. 아니면 버벅임 횟수는 추정이다.
    pub measured: bool,
    pub fps: Option<f32>,
    /// 가장 느린 1% 프레임의 속도.
    pub low: Option<f32>,
    /// 화면에 그릴 초당 프레임. 최대 240칸.
    pub line: Vec<Option<f32>>,
    pub stutters: Vec<Stutter>,
    pub mem_peak: f32,
    pub mem_total: u64,
    pub boosted: bool,
}

/// 게임 한 판 동안의 누적값.
#[derive(Default)]
pub struct Recorder {
    past: Vec<Tick>,
    /// 0.5ms 칸의 프레임 개수.
    hist: Vec<u32>,
    fps: Vec<Option<f32>>,
    pub session: Session,
}

impl Recorder {
    pub fn new(session: Session) -> Recorder {
        Recorder { hist: vec![0; 2000], session, ..Recorder::default() }
    }

    pub fn push(&mut self, t: Tick, vram_total: Option<u64>) {
        self.session.secs = t.t;
        if let Some(f) = t.free() {
            self.session.mem_peak = self.session.mem_peak.max(100.0 - f);
            self.session.mem_total = t.mem.map_or(0, |m| m.1);
        }
        for (ms, _) in t.frames.iter().filter(|f| f.0 < LOADING_MS && t.front) {
            self.hist[((ms * 2.0) as usize).min(1999)] += 1;
            self.session.measured = true;
        }
        self.fps.push((t.front && !t.frames.is_empty()).then_some(t.frames.len() as f32));
        self.past.push(t);
        if self.past.len() > 60 {
            self.past.remove(0);
        }
        if let Some(s) = detect(&self.past, vram_total) {
            // 이어진 버벅임은 한 번으로 센다. 가장 길게 멈춘 순간을 남긴다.
            let list = &mut self.session.stutters;
            let full = list.len() >= 2000;
            match list.last_mut() {
                Some(l) if s.t - l.t <= 2 => {
                    if s.ms > l.ms {
                        let t = l.t;
                        *l = Stutter { t, ..s };
                    }
                }
                _ if full => {}
                _ => list.push(s),
            }
        }
        self.sum();
    }

    pub fn now_fps(&self) -> Option<f32> {
        self.fps.last().copied().flatten()
    }

    fn sum(&mut self) {
        let n: u32 = self.hist.iter().sum();
        if n >= 100 {
            let total: f64 = self.hist.iter().enumerate().map(|(i, c)| (i as f64 + 0.5) / 2.0 * f64::from(*c)).sum();
            self.session.fps = Some((f64::from(n) / total * 1000.0) as f32);
            let (mut left, mut i) = (n / 100, self.hist.len());
            while i > 0 {
                i -= 1;
                if self.hist[i] > left {
                    break;
                }
                left -= self.hist[i];
            }
            self.session.low = Some(1000.0 / ((i as f32 + 0.5) / 2.0));
        }
    }

    pub fn finish(mut self) -> Session {
        let step = self.fps.len().div_ceil(240).max(1);
        self.session.line = self.fps.chunks(step).map(|c| middle(c.iter().flatten().copied().collect())).collect();
        self.session
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Finding {
    pub cause: Cause,
    pub count: usize,
    /// 같은 원인이 여러 번 겹쳤는지. 아니면 추정이다.
    pub sure: bool,
    pub title: String,
    pub detail: String,
    pub todo: Vec<String>,
}

/// 게임이 끝난 뒤의 설명. 많은 원인부터.
pub fn explain(s: &Session) -> Vec<Finding> {
    let tarkov = s.exe.starts_with("escapefromtarkov");
    let all = [Cause::Memory, Cause::Vram, Cause::Heat, Cause::OtherDisk, Cause::OtherCpu, Cause::Cpu, Cause::Gpu, Cause::Loading, Cause::Inside];
    let mut out: Vec<Finding> = all.into_iter().filter_map(|cause| {
        let list: Vec<&Stutter> = s.stutters.iter().filter(|x| x.cause == cause).collect();
        if list.is_empty() {
            return None;
        }
        let mut who: Vec<(&str, usize)> = vec![];
        for n in list.iter().filter_map(|x| x.who.as_deref()) {
            match who.iter_mut().find(|w| w.0 == n) {
                Some(w) => w.1 += 1,
                None => who.push((n, 1)),
            }
        }
        who.sort_by_key(|w| std::cmp::Reverse(w.1));
        let ours = list.iter().any(|x| x.who.is_some() && !x.system);
        let names = who.iter().take(3).map(|w| w.0).collect::<Vec<_>>().join(", ");
        let (title, detail, mut todo): (String, String, Vec<&str>) = match cause {
            Cause::Memory => ("메모리 부족".into(), format!("메모리가 거의 차서 디스크에서 다시 읽는 동안 멈췄습니다. 최고 {:.0}%까지 썼습니다(전체 {}GB).", s.mem_peak, (s.mem_total as f64 / (1u64 << 30) as f64).round()),
                vec!["게임 전에 브라우저처럼 메모리를 많이 쓰는 프로그램을 직접 종료하십시오."]),
            Cause::Vram => ("그래픽 메모리 부족".into(), "그래픽카드 메모리를 95% 넘게 쓰고 있었습니다. 넘치면 느린 일반 메모리를 대신 씁니다.".into(), vec!["게임 설정에서 텍스처 품질을 한 단계 낮추십시오."]),
            Cause::Heat => ("프로세서 속도 저하".into(), "프로세서나 그래픽카드가 갑자기 느려졌습니다. 열이나 전원 제한일 때 나타납니다.".into(), vec!["통풍구 먼지와 쿨러 동작을 확인하십시오.", "노트북이면 충전기를 꽂으십시오."]),
            Cause::OtherDisk => (format!("다른 프로그램의 디스크 사용: {names}"), "게임 중에 디스크를 많이 읽고 써서 게임이 파일을 늦게 받았습니다.".into(), vec!["업데이트, 다운로드, 백업 시간을 게임하지 않을 때로 바꾸십시오."]),
            Cause::OtherCpu => (format!("다른 프로그램의 프로세서 사용: {names}"), "게임 중에 갑자기 프로세서를 많이 썼습니다.".into(), vec!["위의 게임 모드에서 이 프로그램이 게임에 양보하게 하거나 직접 종료하십시오."]),
            Cause::Cpu => ("프로세서 한계".into(), "프로세서를 거의 끝까지 쓰고 있었습니다.".into(), vec!["게임 설정에서 그림자와 물체 표시 거리를 낮추십시오."]),
            Cause::Gpu => ("그래픽카드 한계".into(), "느린 프레임 대부분을 그래픽카드가 그리고 있었습니다.".into(), vec!["해상도나 그래픽 품질을 한 단계 낮추거나 DLSS, FSR을 켜십시오."]),
            Cause::Loading => ("게임이 파일을 읽는 중".into(), "새 지역이나 물건을 불러오는 순간에 멈췄습니다.".into(), vec!["게임을 가장 빠른 SSD에 설치하십시오.", "하드디스크에 설치했다면 효과가 큽니다."]),
            Cause::Inside => ("게임 안쪽 처리".into(), "그 순간 컴퓨터 쪽 수치는 평소와 같았습니다. 게임 자체의 처리나 서버 지연일 수 있고, 여기서는 구분할 수 없습니다.".into(), vec![]),
        };
        if matches!(cause, Cause::OtherDisk | Cause::OtherCpu) {
            if !ours {
                todo.clear();
            }
            if list.iter().any(|x| x.system) {
                todo.push("Windows나 안티치트가 하는 작업은 끄지 마십시오. 게임 전에 Windows 업데이트를 끝내 두면 줄어듭니다.");
            }
        }
        if tarkov {
            match cause {
                Cause::Memory => todo.extend(["타르코프 설정에서 'Automatic RAM Cleaner'를 켜십시오.", "두세 판마다 게임을 다시 켜면 쌓인 메모리가 비워집니다."]),
                Cause::Cpu | Cause::Inside => todo.push("스트리츠처럼 큰 맵과 AI가 많은 곳에서는 원래 자주 생깁니다. 'Object LOD quality'와 'Overall visibility'를 낮춰 보십시오."),
                _ => {}
            }
        }
        Some(Finding {
            cause, count: list.len(), title, detail, todo: todo.into_iter().map(Into::into).collect(),
            sure: s.measured && list.len() >= 3 && !matches!(cause, Cause::Inside | Cause::Heat | Cause::Loading),
        })
    }).collect();
    out.sort_by_key(|f| std::cmp::Reverse(f.count));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const G: u64 = 1 << 30;

    fn calm(t: u32) -> Tick {
        Tick { t, front: true, cpu: Some(45.0), gpu: Some(90.0), disk: Some(5.0), mem: Some((10 * G, 16 * G)), paging: Some(20.0), vram: Some(5 * G), clock: Some(110.0),
            others: vec![app("chrome.exe", "크롬", 1.0, 1000)], frames: vec![(10.0, 8.0); 100], ..Tick::default() }
    }
    fn app(exe: &str, name: &str, cpu: f32, io: u64) -> App {
        App { exe: exe.into(), name: name.into(), cpu, io, ..App::default() }
    }
    fn play(edit: impl Fn(&mut Tick)) -> Session {
        let mut r = Recorder::new(Session { exe: "escapefromtarkov.exe".into(), ..Session::default() });
        for t in 0..60 {
            let mut k = calm(t);
            if t == 40 {
                edit(&mut k);
            }
            r.push(k, Some(8 * G));
        }
        r.finish()
    }
    fn slow(k: &mut Tick) {
        k.frames.push((180.0, 9.0));
    }
    fn only(s: &Session) -> (Cause, Option<&str>) {
        assert_eq!(s.stutters.len(), 1, "{:?}", s.stutters);
        (s.stutters[0].cause, s.stutters[0].who.as_deref())
    }

    #[test]
    fn a_smooth_game_has_no_stutter() {
        let s = play(|_| {});
        assert!(s.stutters.is_empty() && s.measured && s.line.len() == 60);
        assert!((s.fps.unwrap() - 100.0).abs() < 3.0 && (s.low.unwrap() - 100.0).abs() < 3.0);
    }

    #[test]
    fn each_cause_is_told_apart() {
        assert_eq!(only(&play(slow)), (Cause::Inside, None));
        assert_eq!(only(&play(|k| { slow(k); k.mem = Some((15 * G, 16 * G)); k.paging = Some(9000.0) })), (Cause::Memory, None));
        assert_eq!(only(&play(|k| { slow(k); k.vram = Some(79 * G / 10) })), (Cause::Vram, None));
        assert_eq!(only(&play(|k| { slow(k); k.clock = Some(60.0) })), (Cause::Heat, None));
        assert_eq!(only(&play(|k| { slow(k); k.others[0].cpu = 30.0 })), (Cause::OtherCpu, Some("크롬")));
        assert_eq!(only(&play(|k| { slow(k); k.disk = Some(99.0); k.others[0].io = 90_000_000 })), (Cause::OtherDisk, Some("크롬")));
        assert_eq!(only(&play(|k| { slow(k); k.game_io = 90_000_000 })), (Cause::Loading, None));
        assert_eq!(only(&play(|k| k.frames.push((180.0, 175.0)))), (Cause::Gpu, None));
    }

    #[test]
    fn never_tells_to_close_a_windows_program() {
        let s = play(|k| { slow(k); k.others = vec![App { system: true, ..app("업데이트", "Windows 업데이트", 40.0, 0) }] });
        assert_eq!(only(&s), (Cause::OtherCpu, Some("Windows 업데이트")));
        let f = &explain(&s)[0];
        assert!(f.todo.len() == 1 && f.todo[0].contains("끄지 마십시오"), "{f:?}");
    }

    #[test]
    fn loading_screens_and_other_windows_do_not_count() {
        assert!(play(|k| k.frames.push((9000.0, 5.0))).stutters.is_empty());
        assert!(play(|k| { slow(k); k.front = false }).stutters.is_empty());
        // 게임이 원래 30프레임이면 33ms는 버벅임이 아니다.
        assert!(play(|k| k.frames.push((33.0, 30.0))).stutters.is_empty());
    }

    #[test]
    fn without_frames_only_a_clear_reason_counts() {
        let run = |edit: fn(&mut Tick)| {
            let mut r = Recorder::new(Session::default());
            for t in 0..60 {
                let mut k = Tick { frames: vec![], ..calm(t) };
                if t == 40 {
                    k.gpu = Some(10.0);
                    edit(&mut k);
                }
                r.push(k, None);
            }
            r.finish()
        };
        assert!(run(|_| {}).stutters.is_empty());
        let s = run(|k| { k.mem = Some((15 * G, 16 * G)); k.paging = Some(9000.0) });
        assert_eq!((only(&s).0, s.measured, s.stutters[0].ms), (Cause::Memory, false, None));
        assert!(!explain(&s)[0].sure);
    }

    #[test]
    fn the_report_starts_with_the_most_common_cause() {
        let mut s = Session { exe: "escapefromtarkov.exe".into(), measured: true, mem_peak: 97.0, mem_total: 16 * G, ..Session::default() };
        let add = |c, n: u32| (0..n).map(move |t| Stutter { t: t * 5, ms: Some(90.0), cause: c, who: None, system: false });
        s.stutters = add(Cause::Inside, 1).chain(add(Cause::Memory, 4)).collect();
        let f = explain(&s);
        assert_eq!((f[0].title.as_str(), f[0].count, f[0].sure, f[1].sure), ("메모리 부족", 4, true, false));
        assert!(f[0].todo.iter().any(|t| t.contains("RAM Cleaner")) && f[0].detail.contains("97%"));
    }
}

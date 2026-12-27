// 브라우저에서 화면만 확인할 때 쓰는 예시 데이터. 앱에는 포함되지 않는다.
import type { DirView, Drive, Finding, Progress, FindStatus, Found, GameStatus, Health, Past, Pick, Plan, Report, Spec, Zone } from "./api";
const G = 2 ** 30;
const drive: Drive = { root: "C:\\", label: "", total: 476 * G, free: 55 * G, system: true };
const zone = (id: string, name: string, size: number, dust = 0, locked = false): Zone => ({ id, name, size: size * G, dust: dust * G, locked, path: `C:\\${name}`, note: locked ? "시스템 파일이라 정리 대상에서 제외" : "" });
const find = (id: string, grade: Finding["grade"], icon: string, title: string, size: number, more: Partial<Finding> = {}): Finding => ({
  id, grade, icon, title, size: size * G, count: 2, counted: grade !== "keep", guess: false,
  what: "앱이 빨리 열리도록 저장해 둔 사본입니다.", why: "앱을 쓸수록 자동으로 쌓입니다.", effect: "앱이 필요할 때 다시 만듭니다. 처음 한두 번은 느리게 열릴 수 있습니다.",
  items: [1, 2].map((n) => ({ path: `C:\\Users\\demo\\AppData\\Local\\Example\\very-long-folder-name-for-wrapping\\<b>${title}</b>-${n}.dat`, size: (size * G) / 2, changed: 1.7e9, group: null, keep: false, cloud: n === 2 })), ...more });
const report: Report = {
  drive, files: 812345, bytes: 410 * G, denied: 12, elapsedMs: 83000, compareSkipped: false, safe: 14.2 * G, check: 43 * G,
  zones: [zone("windows", "Windows", 44, 0, true), zone("videos", "영상", 118, 9.1), zone("apps", "설치된 앱", 96, 0, true), zone("appdata", "앱 데이터", 61, 14.2), zone("downloads", "다운로드", 47, 22.6), zone("photos", "사진", 31), zone("dir:source", "source", 23.5, 11.3), zone("rest", "그 외", 0.5)],
  findings: [
    find("installers", "check", "download-simple", "오래된 설치 파일", 22.6), find("browser", "safe", "browser", "브라우저 캐시", 14.2),
    find("modules", "check", "package", "오래된 프로젝트의 node_modules", 11.3), find("duplicates", "check", "copy", "중복 파일", 9.1, { items: [0, 1, 2, 3].map((n) => ({ path: `C:\\Users\\demo\\Videos\\clip${n}.mp4`, size: 4.5 * G, changed: 1.7e9, group: n >> 1, keep: n % 2 === 0, cloud: false })) }),
    find("unused", "check", "calendar-blank", "1년 넘게 바뀌지 않은 파일", 30, { counted: false, guess: true }), find("hiber", "keep", "moon", "최대 절전 모드 파일", 12.7, { count: 1 }),
  ],
};
let begun = 0, cancelled = false;
const progress = (): Progress => {
  const pct = begun ? Math.min(100, (Date.now() - begun) / 40) : 0;
  const phase = !begun ? "idle" : pct >= 100 ? "done" : "scan";
  const at = pct < 5 ? 0 : pct < 70 ? 1 : pct < 75 ? 2 : 3, from = [0, 5, 70, 75], span = [5, 65, 5, 25];
  const names = [["캐시 위치 확인", "count", 10], ["파일 크기 읽기", "bytes", 421 * G], ["중복 후보 찾기", "count", 340], ["파일 내용 비교", "bytes", 38 * G]] as const;
  return { phase, pct, files: Math.round(pct * 8123), bytes: pct * 4 * G, path: "C:\\Users\\demo\\AppData\\Local\\Packages\\Something", elapsedMs: Date.now() - begun, cancelled, error: null,
    stages: names.map(([title, unit, total], i) => { const p = i < at ? 100 : i > at ? 0 : ((pct - from[i]) / span[i]) * 100; return { id: title, title, unit, total: i > at ? 0 : total, done: (total * p) / 100, pct: p, state: i < at ? "done" : i > at ? "wait" : "run" }; }) };
};
const specs: Spec[] = [["cpu", "프로세서", "AMD Ryzen 7 7700", "8코어 16스레드, 기본 3.8GHz"], ["graphics-card", "그래픽", "NVIDIA GeForce RTX 4060", "전용 메모리 8GB, 드라이버 32.0.15.6614"], ["memory", "메모리", "16GB", "DDR5 5600MT/s, 슬롯 4개 중 2개 사용"], ["hard-drive", "저장장치", "Samsung SSD 980", "NVMe SSD 512GB, 상태 정상"], ["circuitry", "메인보드", null, ""], ["monitor", "모니터", "2560 x 1440", "144Hz"], ["windows-logo", "Windows", "Windows 11 Home", "24H2, 빌드 26100, 64비트"]].map(([icon, label, value, detail]) => ({ icon, label, value, detail }) as Spec);

const history: Past[] = [
  { id: 2, at: 1.798e9, ended: 1.798e9, drive: "C:\\", items: [1, 2, 3].map((n) => ({ path: `C:\\Users\\demo\\Downloads\\setup-${n}.exe`, size: n * G, files: 1, title: "오래된 설치 파일", state: n === 3 ? "restored" : "sent" })) },
  { id: 1, at: 1.79e9, ended: 1.79e9, drive: "C:\\", items: [{ path: "C:\\Users\\demo\\AppData\\Local\\Cache", size: G, files: 800, title: "브라우저 캐시", state: "gone" }] },
];
const wave = (base: number, amp: number) => Array.from({ length: 140 }, (_, i) => Math.max(0, Math.min(100, base + amp * Math.sin(i / 7) + (amp / 2) * Math.sin(i / 2.3) + ((Date.now() / 2000 + i) % 5))));
const health = (): Health => ({ ready: true, every: 2, cpu: wave(22, 12), mem: wave(88, 2), disk: wave(8, 9), gpu: wave(14, 6), memUsed: 14.6 * G, memTotal: 16 * G, gpuTemp: 54, uptime: 9.3 * 86400,
  apps: [["chrome.exe", "크롬", 6, 6.1, 4], ["Windows 서비스", "Windows 서비스", 1.2, 1.1, 0], ["code.exe", "Visual Studio Code", 3, 1.9, 1], ["kakaotalk.exe", "카카오톡", 0.3, 0.4, 0], ["dwm.exe", "Windows 화면 표시", 1, 0.2, 7]].map(([exe, name, cpu, mem, gpu], i) => ({ exe, name, cpu, mem: Number(mem) * G, gpu, io: 0, count: i ? 3 : 24, system: String(name).startsWith("Windows") })) as Health["apps"],
  issues: [{ id: "mem", sure: true, title: "크롬이 메모리를 6.1GB 쓰고 있습니다.", detail: "전체 16.0GB 중 14.6GB 사용 중입니다. 메모리가 차면 프로그램을 바꿀 때마다 멈칫합니다.", todo: "안 쓰는 탭을 닫으십시오." }, { id: "uptime", sure: false, title: "9일 동안 다시 시작하지 않았습니다.", detail: "오래 켜 두면 프로그램이 돌려주지 않은 메모리가 쌓일 수 있습니다.", todo: "'시스템 종료'가 아니라 '다시 시작'을 누르십시오." }] });
const st: FindStatus = { running: false, ready: false, files: 0, read: 0, toRead: 0, path: "", indexedAt: null, settings: { contents: false, ocr: false, extra: [] }, folders: ["Downloads", "Desktop", "Documents", "Pictures", "Videos"].map((n) => `C:\\Users\\demo\\${n}`), ocrAvailable: true, error: null };
const search = (text: string, off: string[]): Found => ({ total: 128, chips: ([{ id: "date", what: "date", label: "작년 여름 (2025.6.1 ~ 2025.8.31)" }, { id: "kind", what: "kind", label: "PDF" }, { id: "w:계약서", what: "word", label: "계약서" }] as Found["chips"]).filter((c) => !off.includes(c.id)),
  hits: text.includes("없") ? [] : ["임대차계약서_최종_진짜최종_수정본(2)_스캔_고해상도_다시보냄.pdf", "contract.pdf", "사진.jpg"].map((name, i) => ({ id: i + 1, name, path: `C:\\Users\\demo\\Downloads\\${name}`, ext: name.split(".").pop()!, size: 2.4e6 * (i + 1), date: 1.752e9, cloud: i === 1, all: true, why: ["이름에 '계약서'", "2025.7.14에 저장(작년 여름)"], snippet: i ? null : "…<b>임대인</b>과 임차인은 아래와 같이 계약서를 작성한다. 보증금 오천만 원…" })) });
const played = (id: number, more: Partial<GameStatus["played"][number]> = {}) => ({ id, exe: "escapefromtarkov.exe", name: "타르코프", at: 1.7983e9 - id * 9e4, secs: 2520, measured: true, fps: 92.4, low: 41.2, memPeak: 97, memTotal: 16 * G, boosted: true, known: true,
  line: Array.from({ length: 200 }, (_, i) => i < 12 ? null : 90 + 14 * Math.sin(i / 9) - (i % 37 === 0 ? 45 : 0)), stutters: Array.from({ length: 14 }, (_, i) => ({ t: 300 + i * 150, ms: 180, cause: "memory", who: null })),
  findings: [{ cause: "memory", count: 11, sure: true, title: "메모리 부족", detail: "메모리가 거의 차서 디스크에서 다시 읽는 동안 멈췄습니다. 최고 97%까지 썼습니다(전체 16GB).", todo: ["게임 전에 브라우저처럼 메모리를 많이 쓰는 프로그램을 직접 종료하십시오.", "타르코프 설정에서 'Automatic RAM Cleaner'를 켜십시오.", "두세 판마다 게임을 다시 켜면 쌓인 메모리가 비워집니다."] }, { cause: "othercpu", count: 3, sure: true, title: "다른 프로그램의 프로세서 사용: 크롬", detail: "게임 중에 갑자기 프로세서를 많이 썼습니다.", todo: ["위의 게임 모드에서 이 프로그램이 게임에 양보하게 하거나 직접 종료하십시오."] }], ...more });
const game: GameStatus = { settings: { watch: false, boost: false, power: true, polite: [], notGames: ["kiosk.exe"] }, live: null, frames: "off", framesError: null, played: [played(1), played(2, { exe: "newgame.exe", name: "New Game", known: false, measured: false, fps: null, low: null, line: [], stutters: [], findings: [], memPeak: 71 })] };
let work = 0;

export async function mock(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
  switch (cmd) {
    case "plan": {
      const parts = (args!.picks as Pick[]).map((p) => { const f = report.findings.find((x) => x.id === p.finding)!, t = f.items.filter((i) => !i.keep && (!p.paths || p.paths.includes(i.path))); return { ...f, files: t.length * 500, size: t.reduce((n, i) => n + i.size, 0), targets: t.map((i) => ({ path: i.path, size: i.size, files: 500, cloud: i.cloud })) }; });
      return { token: 1, parts, size: parts.reduce((n, p) => n + p.size, 0), files: parts.reduce((n, p) => n + p.files, 0), cloud: true, room: 30 * G, fits: parts.length < 3, leftOut: [["C:\\Users\\demo\\a.mp4", "스캔한 뒤 바뀜"]] } satisfies Plan;
    }
    case "send": work = Date.now(); await wait(1500); work = 0; return { size: 48.1 * G, files: 2214, skipped: [["C:\\Users\\demo\\AppData\\Local\\Google\\Chrome\\User Data\\Default\\Cache", "다른 프로그램이 사용 중"]], cancelled: false };
    case "restore": return { size: G, files: 1, skipped: [["C:\\a.txt", "원래 자리에 같은 이름이 있음"]], cancelled: false };
    case "work": return { running: work > 0, done: Date.now() - work, total: 1500, path: "C:\\Users\\demo\\AppData\\Local\\Temp\\x" };
    case "history": return history;
    case "bins": return [{ root: "C:\\", size: 3.2 * G, count: 214 }];
    case "health": return health();
    case "startups": return [["카카오톡", true], ["Microsoft Teams", true], ["Steam", false]].map(([name, on]) => ({ name, on }));
    case "find_status": return { ...st };
    case "find_start": st.ready = true; st.files = 48213; st.indexedAt = 1.7983e9; st.settings = args!.settings as FindStatus["settings"]; return true;
    case "find_search": return search(String(args!.text), args!.off as string[]);
    case "find_preview": return { text: "임대차 계약서\n임대인과 임차인은 아래와 같이 계약을 체결한다. ".repeat(12), image: null };
    case "game_status": return structuredClone({ ...game, live: game.settings.boost && game.frames === "on" ? { exe: "escapefromtarkov.exe", name: "타르코프", secs: 754, fps: 88, stutters: 3, top: "메모리 부족", power: true, polite: ["크롬", "Microsoft Teams"] } : null });
    case "game_set": game.settings = args!.settings as GameStatus["settings"]; return;
    case "game_frames": game.frames = args!.on ? "on" : "off"; return;
    case "game_forget": game.played = []; return;
    case "game_programs": return ["크롬", "Microsoft Teams", "카카오톡", "Visual Studio Code", "OneDrive", "Adobe Creative Cloud Desktop", "Spotify"].map((name, i) => ({ exe: `p${i}.exe`, name }));
    case "game_checks": return [[false, "모니터 주사율", "60Hz로 쓰고 있습니다. 이 모니터는 165Hz까지 됩니다.", "display"], [false, "메모리 용량", "16GB. 타르코프 스트리츠 같은 큰 맵은 32GB를 권합니다.", null], [true, "Windows 게임 모드", "켜져 있습니다.", null], [true, "메모리 개수", "2개 꽂혀 있습니다.", null]].map(([ok, title, detail, open]) => ({ ok, title, detail, open }));
    case "pick_folder": return "D:\\자료";
    case "drives": return [drive, { ...drive, root: "D:\\", total: 931 * G, free: 400 * G, system: false }];
    case "start": begun = Date.now(); cancelled = false; return true;
    case "progress": return progress();
    case "cancel": begun = 0; cancelled = true; return;
    case "skip_compare": begun = 1; return;
    case "report": return report;
    case "computer": return specs;
    case "children": { const path = String(args?.path); return { path, parent: path === "C:\\" ? null : "C:\\", size: 100 * G, rest: 3 * G, rows: [50, 25, 12, 7, 3].map((n) => ({ name: `folder ${n}`, path: `C:\\folder ${n}`, size: n * G, files: n * 100, dir: n !== 7 })) } satisfies DirView; }
  }
}

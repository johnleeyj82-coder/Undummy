// 브라우저에서 화면만 확인할 때 쓰는 예시 데이터. 앱에는 포함되지 않는다.
import type { DirView, Drive, Finding, Progress, Report, Spec, Zone } from "./api";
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

export async function mock(cmd: string, args?: Record<string, unknown>): Promise<unknown> {
  switch (cmd) {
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

import { api, type DirView, type Drive, type Progress, type Report, type Spec, type Zone } from "./api";
import { $, type Actions, html, main, num, size, time, toast } from "./base";
import * as clean from "./clean";
import * as find from "./find";
import * as game from "./game";
import * as health from "./health";
import { Html, icon } from "./icons";
import { treemap } from "./treemap";

type Tab = "home" | "clean" | "find" | "health" | "game" | "specs" | "history";
const nav = $("#nav");

const state = {
  tab: "home" as Tab, drives: [] as Drive[], root: "", progress: null as Progress | null, report: null as Report | null,
  after: false, zone: "", view: "list" as "list" | "map", dir: null as DirView | null, specs: null as Spec[] | null, notice: "",
};

function drawNav() {
  const tabs: [Tab, string, string][] = [["home", "house-simple", "홈"], ["clean", "package", "용량 정리"], ["find", "magnifying-glass", "파일 찾기"], ["health", "pulse", "상태 진단"], ["game", "game-controller", "게임"], ["specs", "desktop-tower", "컴퓨터 사양"], ["history", "clock-counter-clockwise", "정리 기록"]];
  nav.innerHTML = html`<b>Undummy</b>${tabs.map(([id, ic, name]) => html`<button data-do="tab" data-v="${id}" ${state.tab === id ? new Html('aria-current="page"') : ""}>${icon(ic)}${name}</button>`)}`.s;
}

function startView(): Html {
  const d = state.drives.find((x) => x.root === state.root);
  return html`<header><h1>저장 공간 스캔</h1><p class="sub">스캔은 파일을 읽기만 합니다. 삭제는 목록을 확인한 뒤에만 합니다.</p></header>
    ${state.notice && html`<p class="notice">${state.notice}</p>`}
    <fieldset class="card pad"><legend>드라이브</legend>
      ${state.drives.map((x) => html`<label class="drive"><input type="radio" name="drive" value="${x.root}" ${x.root === state.root ? new Html("checked") : ""}>${icon("hard-drive")}<b>${x.root.replace("\\", "")}</b><span class="sub">전체 ${size(x.total)}, 남은 공간 ${size(x.free)}</span></label>`)}
      ${!state.drives.length && html`<p>스캔할 수 있는 드라이브가 없습니다.</p>`}</fieldset>
    <dl class="card pad facts">
      <dt>읽는 것</dt><dd>파일의 이름, 크기, 날짜. 크기가 같은 5MB 이상 파일은 중복인지 확인하려고 내용도 읽습니다.</dd>
      <dt>전송</dt><dd>없음. 모든 작업은 이 컴퓨터 안에서만 합니다.</dd>
      <dt>권한</dt><dd>관리자 권한은 쓰지 않습니다. 접근이 막힌 폴더는 건너뛰고 개수를 알립니다.</dd></dl>
    ${health.statusLine()}
    <div class="end"><button class="main" data-do="start" ${d ? "" : new Html("disabled")}>스캔 시작</button></div>`;
}

const amount = (s: Progress["stages"][number], v: number) => s.unit === "bytes" ? size(v) : `${num(v)}개`;
function scanView(p: Progress): Html {
  return html`<header><h1><span data-p="pct"></span>% 스캔 중</h1><p class="sub"><span data-p="files"></span>개 파일, <span data-p="time"></span> 경과</p></header>
    <div class="bar" role="progressbar" aria-label="전체 진행률" aria-valuemin="0" aria-valuemax="100"><i></i></div>
    <ol class="card pad stages">${p.stages.map((s) => html`<li data-stage="${s.id}"><span class="mark"></span><b>${s.title}</b><span class="sub amount"></span><span class="pct"></span></li>`)}</ol>
    <p class="path sub" data-p="path"></p>
    <div class="end"><button data-do="skip" hidden>중복 비교 건너뛰기</button><button data-do="cancel">스캔 취소</button></div>`;
}
/** 진행 중에는 바뀐 글자만 고친다. */
function tick(p: Progress) {
  const set = (k: string, v: string) => { const e = main.querySelector(`[data-p=${k}]`); if (e && e.textContent !== v) e.textContent = v; };
  set("pct", String(Math.floor(p.pct))); set("files", num(p.files)); set("time", time(p.elapsedMs)); set("path", p.path);
  const bar = main.querySelector<HTMLElement>(".bar");
  bar?.setAttribute("aria-valuenow", String(Math.floor(p.pct)));
  bar?.firstElementChild?.setAttribute("style", `transform:scaleX(${p.pct / 100})`);
  main.querySelectorAll<HTMLElement>("[data-stage]").forEach((li, i) => {
    const s = p.stages[i];
    if (li.dataset.state !== s.state) {
      li.dataset.state = s.state;
      li.querySelector(".mark")!.innerHTML = icon({ wait: "circle", run: "spinner-gap", done: "check-circle", skip: "minus-circle" }[s.state]).s;
    }
    li.querySelector(".amount")!.textContent = s.state === "wait" ? "대기" : s.state === "run" && s.total ? `${amount(s, s.done)} / ${amount(s, s.total)}` : s.state === "skip" ? "건너뜀" : amount(s, s.done);
    li.querySelector(".pct")!.textContent = s.state === "wait" ? "" : `${Math.floor(s.pct)}%`;
  });
  const skip = main.querySelector<HTMLElement>("[data-do=skip]");
  if (skip) skip.hidden = p.stages.findIndex((s) => s.state === "run") < 2;
}

function room(r: Report): Html {
  const W = Math.max(main.clientWidth - 108, 480), H = Math.max(300, Math.min(520, innerHeight - 400));
  const gain = state.after ? r.safe + r.check : 0;
  const zones: Zone[] = r.zones.map((z) => ({ ...z, size: z.size - (state.after ? z.dust : 0), dust: state.after ? 0 : z.dust }));
  const free = r.drive.free + gain, used = zones.reduce((n, z) => n + z.size, 0);
  const fw = (free / (free + used)) * W, pc = (v: number, t: number) => `${((v / t) * 100).toFixed(3)}%`;
  return html`<div class="room" style="height:${H + 20}px">
    ${treemap(zones, 0, 0, W - fw, H).map(({ item: z, x, y, w, h }) => {
      const dh = z.size ? (z.dust / z.size) * h : 0, name = w > 84 && h - dh > 58, row = !name && w > 150 && h - dh > 30;
      const label = `${z.name} ${size(z.size)}${z.dust ? `, 정리 가능 ${size(z.dust)}` : ""}`;
      return html`<button class="zone ${z.locked ? "locked" : ""}" data-do="zone" data-v="${z.id}" aria-pressed="${state.zone === z.id}" aria-label="${label}" title="${label}" style="left:${pc(x, W)};top:${pc(y, H)};width:${pc(w, W)};height:${pc(h, H)}">
        <span class="box">${(name || row) && html`<span class="name ${row ? "row" : ""}"><span>${z.locked && icon("lock-simple", 16)}<span>${z.name}</span></span><b class="${w < 110 ? "s" : ""}">${size(z.size)}</b></span>`}
        ${dh > 0 && html`<span class="dust" style="height:${pc(dh, h)}">${dh > 19 && w > 76 && size(z.dust)}</span>`}</span></button>`;
    })}
    <div class="free" style="width:${pc(fw, W)}">${fw > 62 && html`빈 공간<b class="${fw < 90 ? "s" : ""}">${size(free)}</b>`}</div></div>`;
}

function homeView(r: Report): Html {
  const can = r.safe + r.check, z = r.zones.find((x) => x.id === state.zone);
  const info = z ? `${z.name} ${size(z.size)}. ${z.note || (z.dust ? `정리 가능 ${size(z.dust)}` : "정리할 파일 없음")}` : state.after ? "정리 후 예상 모습" : can ? "노란색: 정리 가능한 파일" : "칸 넓이는 용량입니다.";
  return html`<header class="split"><div><h1>${can ? `${size(can)} 정리 가능` : "정리할 파일 없음"}</h1><p class="sub">${r.drive.root.replace("\\", "")} 남은 공간 ${size(r.drive.free)}${can > 0 && `, 정리 후 ${size(r.drive.free + can)}`}</p></div>
      <button class="main" data-do="tab" data-v="clean">${can ? "정리할 파일 보기" : "용량 자세히 보기"}</button></header>
    ${room(r)}
    <div class="split"><p class="key" aria-live="polite">${can > 0 && !state.after && html`<i class="dust"></i>`}${info}</p>${can > 0 && html`<button data-do="after" aria-pressed="${state.after}">${state.after ? "현재 보기" : "정리 후 보기"}</button>`}</div>
    ${health.statusLine()}
    <div class="split foot"><p class="sub">파일 ${num(r.files)}개, ${time(r.elapsedMs)} 소요${r.denied ? `, 접근이 막힌 폴더 ${num(r.denied)}개 제외` : ""}${r.compareSkipped ? ", 중복 비교 건너뜀" : ""}</p><button data-do="again">다시 스캔</button></div>`;
}

function mapView(d: DirView): Html {
  const W = Math.max(main.clientWidth - 88, 480), H = Math.max(320, innerHeight - 330);
  const rows = [...d.rows.slice(0, 40)], rest = d.rest + d.rows.slice(40).reduce((n, r) => n + r.size, 0);
  const items = [...rows.map((r) => ({ size: r.size, r })), ...(rest ? [{ size: rest, r: null }] : [])];
  return html`<div class="crumb">${d.parent && html`<button data-do="dir" data-v="${d.parent}">${icon("arrow-left", 20)}상위 폴더</button>`}<b class="p">${d.path}</b><span class="sub">${size(d.size)}</span></div>
    <div class="room plain" style="height:${H}px">${treemap(items, 0, 0, W, H).map(({ item: { r, size: n }, x, y, w, h }) => {
      const label = r ? `${r.name} ${size(n)}` : `작은 항목 ${size(n)}`, pos = `left:${(x / W) * 100}%;top:${(y / H) * 100}%;width:${(w / W) * 100}%;height:${(h / H) * 100}%`;
      const inner = html`<span class="box">${w > 70 && h > 50 && html`<span class="name"><span><span>${r?.name ?? "작은 항목"}</span></span><b class="s">${size(n)}</b></span>`}</span>`;
      return r?.dir ? html`<button class="zone" data-do="dir" data-v="${r.path}" title="${label}" aria-label="${label}, 폴더 열기" style="${pos}">${inner}</button>`
        : r ? html`<button class="zone locked" data-do="show" data-v="${r.path}" title="${label}" aria-label="${label}, 폴더에서 보기" style="${pos}">${inner}</button>`
        : html`<div class="zone locked" title="${label}" style="${pos}">${inner}</div>`; })}</div>
    <p class="sub">칸 넓이는 용량입니다. 폴더는 진한 색이고 누르면 열립니다. 파일은 옅은 색이고 누르면 탐색기에서 위치를 보여 줍니다.</p>`;
}

function cleanView(r: Report): Html {
  const tab = (v: "list" | "map", t: string) => html`<button data-do="view" data-v="${v}" aria-pressed="${state.view === v}">${t}</button>`;
  if (clean.flow.step) return clean.flowView();
  return html`<header class="split"><div><h1>${r.safe + r.check ? `${size(r.safe + r.check)} 정리 가능` : "정리할 파일 없음"}</h1><p class="sub">안전 ${size(r.safe)}, 확인 필요 ${size(r.check)}</p></div><div class="seg" role="group" aria-label="보기 방식">${tab("list", "찾은 항목")}${tab("map", "폴더 지도")}</div></header>
    ${state.view === "map" ? (state.dir ? mapView(state.dir) : html`<p>폴더 정보를 읽을 수 없습니다.</p>`) : html`${clean.listView(r)}${clean.footer(r)}`}`;
}

function specsView(): Html {
  const s = state.specs;
  return html`<header class="split"><div><h1>컴퓨터 사양</h1><p class="sub">컴퓨터 이름과 일련번호는 읽지 않습니다.</p></div><button class="main" data-do="copy" ${s ? "" : new Html("disabled")}>${icon("copy")}<span id="copy">사양 복사</span></button></header>
    ${s ? html`<dl class="card specs">${s.map((x) => html`<div><dt>${icon(x.icon, 26)}${x.label}</dt><dd><b>${x.value ?? "확인 불가"}</b><span class="sub">${x.detail}</span></dd></div>`)}</dl>` : html`<p class="sub">사양을 읽는 중</p>`}`;
}

const scanning = () => state.progress?.phase === "scan";
/** 스캔 결과를 보여 주는 화면인지. */
const disk = () => state.tab === "home" || state.tab === "clean";
function view(): Html {
  switch (state.tab) {
    case "specs": return specsView();
    case "health": return health.healthView();
    case "game": return game.gameView();
    case "find": return find.findView();
    case "history": return clean.flow.step === "work" ? clean.flowView() : clean.historyView();
  }
  if (scanning()) return scanView(state.progress!);
  if (!state.report) return startView();
  return state.tab === "clean" ? cleanView(state.report) : homeView(state.report);
}
function draw() {
  drawNav();
  // 긴 목록을 보던 위치를 지킨다.
  const at = [...main.querySelectorAll<HTMLElement>("[data-list]")].map((e) => [e.dataset.list, e.scrollTop] as const), top = main.scrollTop;
  main.innerHTML = view().s;
  main.scrollTop = top;
  for (const [id, y] of at) main.querySelector(`[data-list="${id}"]`)?.scrollTo(0, y);
  clean.marks();
  if (scanning() && disk()) tick(state.progress!);
}
/** 다시 그려도 키보드 위치를 잃지 않게 한다. */
function redraw() {
  const a = document.activeElement as HTMLElement | null, d = a?.dataset.do, v = a?.dataset.v;
  draw();
  if (d) [...document.querySelectorAll<HTMLElement>(`[data-do="${d}"]`)].find((e) => e.dataset.v === v)?.focus({ preventScroll: true });
}

async function poll() {
  const p = await api.progress();
  const started = !scanning();
  state.progress = p;
  if (p.phase === "scan") {
    if (started) draw(); else if (disk()) tick(p);
    setTimeout(poll, 250);
    return;
  }
  if (p.phase === "done") {
    state.report = await api.report();
    state.dir = state.report && await api.children(state.report.drive.root);
    if (state.report) clean.preselect(state.report);
    toast("스캔 완료");
  } else state.notice = p.error ?? (p.cancelled ? "스캔을 취소했습니다." : "");
  if (disk()) draw();
}

/** 삭제나 복원 뒤에 결과와 남은 공간을 다시 읽는다. */
async function refresh() {
  if (!state.report) return;
  state.report = await api.report();
  state.after = false; state.zone = "";
  redraw();
}
clean.setup({ draw: redraw, refresh, report: () => state.report });
game.setup(() => { if (state.tab === "game") redraw(); });
find.setup(() => { if (state.tab === "find") redraw(); });

const actions: Actions = {
  ...clean.actions, ...find.actions, ...health.actions, ...game.actions,
  tab: async (v) => {
    if (clean.flow.step === "work") { toast("파일을 옮기는 중입니다."); return; }
    clean.flow.step = "";
    state.tab = v as Tab; draw(); main.scrollTop = 0;
    if (v === "find") await find.enter();
    if (v === "history") await clean.loadHistory();
    if (v === "health") await Promise.all([health.tick(true), health.loadStartups()]);
    if (v === "game") await game.enter();
    if (v === "specs" && !state.specs) { state.specs = await api.computer(); if (state.tab === "specs") redraw(); }
  },
  start: async () => { state.notice = ""; state.after = false; state.zone = ""; await api.start(state.root); await poll(); },
  again: async () => { state.report = null; state.progress = null; state.drives = await api.drives(); draw(); },
  cancel: () => api.cancel(), skip: () => api.skipCompare(),
  zone: (v) => { state.zone = state.zone === v ? "" : v; redraw(); },
  after: () => { state.after = !state.after; state.zone = ""; redraw(); },
  view: (v) => { state.view = v as "list" | "map"; redraw(); },
  dir: async (v) => { state.dir = (await api.children(v)) ?? state.dir; draw(); main.querySelector<HTMLElement>("[data-do=dir]")?.focus(); },
  show: (v) => api.show(v),
  copy: async () => { await navigator.clipboard.writeText(state.specs!.map((s) => `${s.label}: ${s.value ?? "확인 불가"}${s.detail && ` (${s.detail})`}`).join("\n")); toast("복사됨"); },
};
document.addEventListener("click", async (e) => {
  const b = (e.target as Element).closest<HTMLElement>("[data-do]");
  if (!b) return;
  try { await actions[b.dataset.do!](b.dataset.v ?? "", b as HTMLInputElement); } catch (err) { toast(typeof err === "string" ? err : "작업을 완료하지 못했습니다."); }
});
document.addEventListener("change", (e) => { const t = e.target as HTMLInputElement; if (t.name === "drive") state.root = t.value; });
let resize = 0;
addEventListener("resize", () => { clearTimeout(resize); resize = window.setTimeout(() => { if (state.report && disk() && !scanning() && !clean.flow.step) redraw(); }, 150); });

/** 상태는 진단 화면에서 2초, 홈에서 10초마다 읽고, 창이 가려져 있으면 읽지 않는다. */
let beat = 0;
setInterval(async () => {
  if (state.tab === "game" && !document.hidden) await game.tick().catch(() => {});
  if (document.hidden || (state.tab !== "health" && (state.tab !== "home" || scanning() || beat++ % 5))) return;
  const was = health.statusLine().toString();
  await health.tick(state.tab === "health").catch(() => {});
  if (state.tab === "home" && !scanning() && health.statusLine().toString() !== was) redraw();
}, 2000);

draw();
api.drives().then((d) => { state.drives = d; state.root = d[0]?.root ?? ""; draw(); }, () => { state.notice = "드라이브를 읽을 수 없습니다."; draw(); });

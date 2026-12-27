import { api, type Bin, type Entry, type Finding, type Outcome, type Past, type Plan, type Report } from "./api";
import { type Actions, ask, attr, date, grade, html, main, num, showButton, size, toast } from "./base";
import { Html, icon } from "./icons";

/** 고른 항목. true면 그 항목 전체. */
const picked = new Map<string, true | Set<string>>();
const open = new Set<string>(), checked = new Set<string>();
export const flow = { step: "" as "" | "plan" | "review" | "work" | "done", plan: null as Plan | null, out: null as Outcome | null, label: "" };
let past: Past[] | null = null, bins: Bin[] = [], draw = () => {}, refresh = async () => {}, report: () => Report | null = () => null;

export function setup(o: { draw: () => void; refresh: () => Promise<void>; report: () => Report | null }) { ({ draw, refresh, report } = o); }

/** 스캔이 끝나면 안전한 항목만 미리 고른다. 문서, 사진, 영상은 고르지 않는다. */
export function preselect(r: Report) {
  picked.clear(); open.clear(); flow.step = "";
  for (const f of r.findings) if (f.grade === "safe" && f.counted) picked.set(f.id, true);
}

const pickable = (f: Finding) => f.grade !== "keep" && f.id !== "bin";
const has = (f: Finding, path: string) => { const p = picked.get(f.id); return p === true || !!p?.has(path); };
function sum(r: Report) {
  let bytes = 0, items = 0;
  for (const f of r.findings) {
    const p = picked.get(f.id);
    if (!p) continue;
    items++;
    bytes += p === true ? f.size : f.items.filter((i) => p.has(i.path)).reduce((n, i) => n + i.size, 0);
  }
  return { bytes, items };
}

function findingView(f: Finding): Html {
  const show = open.has(f.id), cloud = f.items.some((i) => i.cloud), can = pickable(f), p = picked.get(f.id);
  let group: number | null = null;
  return html`<section class="find"><div class="top">${can && f.counted ? html`<label class="pick"><input type="checkbox" data-do="pick" data-v="${f.id}" ${attr(p === true, "checked")} ${attr(p && p !== true, "data-some")}>${icon(f.icon, 26)}<h2>${f.title}</h2></label>` : html`${icon(f.icon, 26)}<h2>${f.title}</h2>`}${grade(f.grade)}${f.guess && html`<span class="grade">추정</span>`}<b class="gb">${size(f.size)}</b></div>
    <p>${f.what} <span class="sub">${f.why}</span></p><p>${f.effect}</p>
    ${cloud && html`<p class="cloud">${icon("cloud", 20)}클라우드 동기화 파일이 있습니다. 지우면 다른 기기에서도 사라질 수 있습니다.</p>`}
    ${f.id === "bin" ? html`<button class="link" data-do="empty" data-v="${report()?.drive.root}">휴지통 비우기</button>`
      : html`<button class="link" data-do="open" data-v="${f.id}" aria-expanded="${show}">${show ? "목록 접기" : can && !f.counted ? `파일 ${num(f.count)}개, 하나씩 고르기` : `파일 ${num(f.count)}개, 위치 보기`}</button>`}
    ${show && html`<ul class="files ${can ? "picks" : ""}" data-list="${f.id}">${f.items.map((i) => { const first = i.group !== group; group = i.group;
      const name = html`${i.path}${i.keep && html` <em>원본, 유지</em>`}${i.cloud && html` <em>클라우드</em>`}`;
      return html`<li class="${first && i.group != null ? "first" : ""}">${can && (i.keep ? html`<span></span><span class="p">${name}</span>` : html`<input type="checkbox" id="${f.id}:${i.path}" data-do="pickfile" data-v="${f.id}" data-path="${i.path}" ${attr(has(f, i.path), "checked")}><label class="p" for="${f.id}:${i.path}">${name}</label>`)}${!can && html`<span class="p">${name}</span>`}<span class="sub">${date(i.changed)}</span><b>${size(i.size)}</b>${showButton("show", i.path)}</li>`; })}</ul>
      ${f.items.length >= 2000 && html`<p class="sub">용량이 큰 파일부터 ${num(f.items.length)}개만 표시합니다.</p>`}`}</section>`;
}

export function listView(r: Report): Html {
  const part = (title: string, note: string, list: Finding[]) => list.length > 0 && html`<h3>${title}<span class="sub">${note}</span></h3><div class="card">${list.map(findingView)}</div>`;
  return html`${part("정리 가능", "안전한 항목은 미리 선택됨", r.findings.filter((f) => f.counted))}
    ${part("직접 확인할 파일", "필요한 파일일 수 있어 하나씩 골라야 합니다", r.findings.filter((f) => !f.counted && f.grade !== "keep"))}
    ${part("삭제 금지", "Undummy가 건드리지 않는 파일", r.findings.filter((f) => f.grade === "keep"))}
    ${!r.findings.length && html`<p>찾은 항목이 없습니다.</p>`}`;
}

export function footer(r: Report): Html {
  const s = sum(r);
  return html`<div class="sum" id="sum"><p>${s.items ? html`선택 <b>${size(s.bytes)}</b>` : "선택한 항목 없음"}</p><button class="main" data-do="review" ${attr(!s.items, "disabled")}>삭제할 파일 확인</button></div>`;
}

/** 1단계: 무엇이 어떻게 되는지 항목마다 확인한다. */
function reviewView(p: Plan): Html {
  const need = p.parts.filter((x) => x.grade === "check"), left = need.filter((x) => !checked.has(x.id)).length + (p.cloud && !checked.has("cloud") ? 1 : 0);
  return html`<header><h1>삭제할 파일 확인</h1><p class="sub">아직 아무것도 옮기지 않았습니다. 목록을 확인한 뒤 한 번 더 묻습니다.</p></header>
    ${!p.fits && html`<div class="notice"><b>휴지통에 다 들어가지 않습니다.</b><p>더 담을 수 있는 용량은 ${size(p.room)}입니다. 넘치면 Windows가 휴지통의 예전 파일을 영구히 지웁니다. 선택을 줄이거나 휴지통을 먼저 비우십시오.</p></div>`}
    ${p.parts.length > 0 ? html`<div class="card">${p.parts.map((x) => html`<section class="find"><div class="top"><h2>${x.title}</h2>${grade(x.grade)}<b class="gb">${size(x.size)}</b></div>
      <p>${x.what}</p><p><b>삭제하면</b> ${x.effect}</p>
      <button class="link" data-do="open" data-v="plan:${x.id}" aria-expanded="${open.has(`plan:${x.id}`)}">${open.has(`plan:${x.id}`) ? "목록 접기" : `파일 ${num(x.files)}개 보기`}</button>
      ${open.has(`plan:${x.id}`) && html`<ul class="files" data-list="plan:${x.id}">${x.targets.slice(0, 2000).map((t) => html`<li><span class="p">${t.path}${t.cloud && html` <em>클라우드</em>`}</span><span class="sub">${t.files > 1 && `파일 ${num(t.files)}개`}</span><b>${size(t.size)}</b>${showButton("show", t.path)}</li>`)}</ul>${x.targets.length > 2000 && html`<p class="sub">용량이 큰 순서로 2,000개만 표시합니다. 전체는 ${num(x.targets.length)}개입니다.</p>`}`}
      ${x.grade === "check" && html`<label class="agree"><input type="checkbox" data-do="agree" data-v="${x.id}" ${attr(checked.has(x.id), "checked")}>확인함, 삭제해도 됨</label>`}</section>`)}</div>` : html`<p>삭제할 수 있는 파일이 없습니다.</p>`}
    ${p.cloud && html`<label class="notice agree">${icon("cloud", 24)}<input type="checkbox" data-do="agree" data-v="cloud" ${attr(checked.has("cloud"), "checked")}>클라우드 파일은 다른 기기에서도 사라질 수 있음을 확인함</label>`}
    ${p.leftOut.length > 0 && html`<details><summary>제외한 파일 ${num(p.leftOut.length)}개</summary>${reasons(p.leftOut)}</details>`}
    <div class="sum"><p>총 <b>${size(p.size)}</b>, 파일 ${num(p.files)}개${left > 0 && html`<span class="sub">, 확인할 항목 ${left}개 남음</span>`}</p><span class="row"><button data-do="back">취소</button><button class="main" data-do="next" ${attr(left || !p.fits || !p.parts.length, "disabled")}>다음</button></span></div>`;
}

function reasons(list: [string, string][]): Html {
  return html`<ul class="files why">${list.slice(0, 500).map(([path, why]) => html`<li><span class="p">${path}</span><span class="sub">${why}</span></li>`)}</ul>`;
}

function doneView(o: Outcome): Html {
  return html`<header><h1>${o.files ? `${size(o.size)}를 휴지통으로 이동했습니다` : "이동한 파일이 없습니다"}</h1><p class="sub">${o.files > 0 && `파일 ${num(o.files)}개. `}${o.cancelled && "중간에 멈췄습니다. "}${o.files > 0 && "실제 공간은 휴지통을 비워야 늘어납니다."}</p></header>
    ${o.skipped.length > 0 && html`<h3>옮기지 않은 항목 ${num(o.skipped.length)}개<span class="sub">원래 자리에 그대로 있습니다. 사용 중인 파일은 그 앱을 닫고 다시 시도하십시오.</span></h3>${reasons(o.skipped)}`}
    ${o.files > 0 && html`<dl class="card pad facts"><dt>복원</dt><dd>정리 기록에서 원래 자리로 되돌릴 수 있습니다. 휴지통을 비우기 전까지 가능합니다.</dd><dt>공간</dt><dd>며칠 써 보고 문제가 없을 때 휴지통을 비우십시오.</dd></dl>`}
    <div class="end">${o.files > 0 && html`<button data-do="tab" data-v="history">정리 기록</button>`}<button class="main" data-do="back">확인</button></div>`;
}

export function flowView(): Html {
  if (flow.step === "review" && flow.plan) return reviewView(flow.plan);
  if (flow.step === "done" && flow.out) return doneView(flow.out);
  if (flow.step === "plan") return html`<header><h1>목록 확인 중</h1><p class="sub">파일이 스캔 때와 같은지 다시 보고 있습니다.</p></header>`;
  return html`<header><h1>${flow.label}</h1><p class="sub" id="count"></p></header><div class="bar" role="progressbar" aria-label="진행률" aria-valuemin="0" aria-valuemax="100"><i></i></div><p class="path sub" id="now"></p><div class="end"><button data-do="halt">중단</button></div>`;
}

async function watch() {
  while (flow.step === "work") {
    const w = await api.work(), bar = main.querySelector<HTMLElement>(".bar");
    if (bar && w.running) {
      const pct = w.total ? (w.done / w.total) * 100 : 0;
      bar.setAttribute("aria-valuenow", String(Math.floor(pct)));
      bar.firstElementChild!.setAttribute("style", `transform:scaleX(${pct / 100})`);
      main.querySelector("#count")!.textContent = `${num(w.done)} / ${num(w.total)}`;
      main.querySelector("#now")!.textContent = w.path;
    }
    await new Promise((r) => setTimeout(r, 200));
  }
}

async function run(label: string, job: () => Promise<Outcome>): Promise<Outcome> {
  flow.step = "work"; flow.label = label; draw(); void watch();
  try { return await job(); } catch (e) { flow.step = ""; draw(); throw e; }
}

// 정리 기록

const STATE: Record<Entry["state"], string> = { waiting: "", sent: "", restored: "복원함", gone: "휴지통에 없음", skipped: "" };
export function historyView(): Html {
  if (!past) return html`<header><h1>정리 기록</h1><p class="sub">기록을 읽는 중</p></header>`;
  return html`<header><h1>정리 기록</h1><p class="sub">Undummy가 휴지통으로 옮긴 파일입니다. 휴지통을 비우기 전까지 원래 자리로 복원할 수 있습니다.</p></header>
    ${bins.length > 0 && html`<div class="card">${bins.map((b) => html`<div class="binrow">${icon("trash", 26)}<span>${b.root.replace("\\", "")} 휴지통 <b>${size(b.size)}</b><span class="sub"> 항목 ${num(b.count)}개. 비워야 실제 공간이 늘어납니다.</span></span><button data-do="empty" data-v="${b.root}">휴지통 비우기</button></div>`)}</div>`}
    ${past.length ? html`<div class="card">${past.map((r) => {
      const can = r.items.filter((i) => i.state === "sent"), total = r.items.reduce((n, i) => n + i.size, 0), titles = [...new Set(r.items.map((i) => i.title))], key = `past:${r.id}`, show = open.has(key);
      return html`<section class="find"><div class="top"><h2>${new Date(r.at * 1000).toLocaleString("ko-KR", { month: "long", day: "numeric", hour: "numeric", minute: "2-digit" })}</h2><b class="gb">${size(total)}</b></div>
        <p>${titles.join(", ")}</p><div class="split"><button class="link" data-do="open" data-v="${key}" aria-expanded="${show}">${show ? "목록 접기" : `항목 ${num(r.items.length)}개 보기`}</button>
        ${can.length ? html`<button data-do="restore" data-v="${r.id}">${icon("arrow-counter-clockwise", 20)}${can.length === r.items.length ? "모두 복원" : `남은 ${num(can.length)}개 복원`}</button>` : html`<span class="sub">${r.items.every((i) => i.state === "restored") ? "복원함" : "복원할 파일 없음"}</span>`}</div>
        ${show && html`<ul class="files" data-list="${key}">${r.items.slice(0, 2000).map((i) => html`<li><span class="p">${i.path}</span><span class="sub">${STATE[i.state]}</span><b>${size(i.size)}</b>${i.state === "sent" ? html`<button class="ic" data-do="restore" data-v="${r.id}" data-path="${i.path}" aria-label="복원" title="복원">${icon("arrow-counter-clockwise", 20)}</button>` : html`<span></span>`}</li>`)}</ul>`}</section>`; })}</div>`
      : html`<p>아직 정리한 파일이 없습니다.</p>`}`;
}

export async function loadHistory() { [past, bins] = await Promise.all([api.history(), api.bins()]); draw(); }

async function restore(id: number, path?: string) {
  const list = path ? [path] : null, o = await run("복원하는 중", () => api.restore(id, list));
  flow.step = "";
  await loadHistory();
  if (o.skipped.length) await ask(html`<h2>복원하지 못한 항목 ${num(o.skipped.length)}개</h2>${reasons(o.skipped)}`, "확인", false);
  else toast(`${size(o.size)} 복원함`);
  await refresh();
}

async function empty(root: string) {
  const b = (await api.bins()).find((x) => x.root === root);
  if (!b) { toast("휴지통이 비어 있습니다."); return; }
  const ok = await ask(html`<h2>${root.replace("\\", "")} 휴지통을 비울까요?</h2><p>항목 ${num(b.count)}개, ${size(b.size)}를 영구히 삭제합니다.</p>
    <dl class="facts"><dt>대상</dt><dd>Undummy가 옮긴 파일과 직접 지운 파일 모두</dd><dt>복원</dt><dd><b>할 수 없습니다.</b></dd><dt>공간</dt><dd>${size(b.size)} 늘어납니다.</dd></dl>`, "영구 삭제");
  if (!ok) return;
  toast("휴지통 비우는 중");
  await api.emptyBin(b);
  toast("휴지통을 비웠습니다.");
  await refresh();
  if (past) await loadHistory();
}

const find = (id: string) => report()?.findings.find((f) => f.id === id);
/** 체크 하나 때문에 화면 전체를 다시 그리지 않는다. */
function sync(f: Finding) {
  const p = picked.get(f.id), box = main.querySelector<HTMLInputElement>(`[data-do=pick][data-v="${f.id}"]`), r = report();
  if (box) { box.checked = p === true; box.indeterminate = !!p && p !== true; }
  main.querySelectorAll<HTMLInputElement>(`[data-do=pickfile][data-v="${f.id}"]`).forEach((e) => (e.checked = has(f, e.dataset.path!)));
  if (r) main.querySelector("#sum")!.outerHTML = footer(r).s;
}
export const marks = () => main.querySelectorAll<HTMLInputElement>("[data-some]").forEach((e) => (e.indeterminate = true));

export const actions: Actions = {
  open: (v) => { if (!open.delete(v)) open.add(v); draw(); },
  pick: (v) => { const f = find(v)!; if (picked.get(v) === true) picked.delete(v); else picked.set(v, true); sync(f); },
  pickfile: (v, el) => {
    const f = find(v)!, all = f.items.filter((i) => !i.keep).map((i) => i.path), now = picked.get(v);
    const set = new Set(now === true ? all : now ?? []);
    if (!set.delete(el.dataset.path!)) set.add(el.dataset.path!);
    if (!set.size) picked.delete(v); else picked.set(v, f.counted && set.size === all.length ? true : set);
    sync(f);
  },
  review: async () => {
    flow.step = "plan"; draw();
    try {
      flow.plan = await api.plan([...picked].map(([finding, p]) => ({ finding, paths: p === true ? null : [...p] })));
      checked.clear(); flow.step = "review";
    } catch (e) { flow.step = ""; draw(); throw e; }
    draw(); main.scrollTop = 0; main.focus();
  },
  agree: (v) => { if (!checked.delete(v)) checked.add(v); draw(); },
  back: () => { flow.step = ""; flow.plan = null; draw(); main.scrollTop = 0; },
  next: async () => {
    const p = flow.plan!;
    // 2단계: 마지막 확인
    const ok = await ask(html`<h2>파일 ${num(p.files)}개를 휴지통으로 이동할까요?</h2><p>${p.parts.map((x) => x.title).join(", ")}</p>
      <dl class="facts"><dt>용량</dt><dd><b>${size(p.size)}</b></dd><dt>복원</dt><dd>정리 기록에서 되돌릴 수 있습니다. 휴지통을 비우기 전까지 가능합니다.</dd><dt>공간</dt><dd>휴지통을 비워야 실제로 늘어납니다.</dd></dl>`, "휴지통으로 이동");
    if (!ok) return;
    flow.out = await run("휴지통으로 옮기는 중", () => api.send(p.token));
    flow.step = "done"; flow.plan = null; picked.clear(); past = null;
    await refresh();
    draw(); main.scrollTop = 0;
  },
  halt: () => api.stopWork(),
  restore: (v, el) => restore(Number(v), el.dataset.path),
  empty: (v) => empty(v),
};

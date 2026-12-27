import { api, type FindStatus, type Found, type Hit, type Preview, type Settings } from "./api";
import { type Actions, ask, attr, date, html, main, num, patch, showButton, size, toast } from "./base";
import { Html, icon } from "./icons";

let st: FindStatus | null = null, set: Settings = { contents: false, ocr: false, extra: [] }, text = "", off: string[] = [], found: Found | null = null;
let openId = 0, preview: Preview | null = null, setting = false, draw = () => {}, turn = 0, wait = 0, fresh = false;
export const setup = (d: () => void) => { draw = d; };

const EXT: Record<string, string> = { pdf: "file-pdf", doc: "file-doc", docx: "file-doc", hwp: "file-doc", hwpx: "file-doc", xls: "file-xls", xlsx: "file-xls", csv: "file-xls", ppt: "file-ppt", pptx: "file-ppt", zip: "file-zip", "7z": "file-zip", jpg: "image", jpeg: "image", png: "image", gif: "image", webp: "image", heic: "image", mp4: "film-strip", mov: "film-strip", mkv: "film-strip", avi: "film-strip", mp3: "music-notes", wav: "music-notes", m4a: "music-notes", txt: "file-text", md: "file-text" };
const TRY = ["작년 여름에 받은 계약서 PDF", "지난달 스크린샷", "제주도에서 찍은 사진", "100MB 이상 동영상"];

function options(s: FindStatus): Html {
  const box = (k: "contents" | "ocr", t: string, d: string, dis = false) => html`<label class="opt"><input type="checkbox" data-do="opt" data-v="${k}" ${attr(set[k], "checked")} ${attr(dis, "disabled")}><span><b>${t}</b><span class="sub">${d}</span></span></label>`;
  return html`<div class="card pad opts">${box("contents", "문서 내용도 읽기", "PDF, 한글, 워드, 엑셀, 파워포인트, 텍스트 안의 글자로 찾습니다.")}
      ${box("ocr", "사진 속 글자도 읽기", s.ocrAvailable ? "사진, 캡처, 스캔한 문서의 글자를 인식합니다. 사진이 많으면 몇 시간 걸릴 수 있습니다. 그동안 다른 작업을 해도 됩니다." : "이 컴퓨터의 Windows에 글자 인식 기능이 없습니다.", !s.ocrAvailable)}
      <div class="dirs"><b>찾을 폴더</b><ul>${s.folders.filter((f) => !set.extra.includes(f)).map((f) => html`<li class="p">${f}</li>`)}${set.extra.map((f) => html`<li class="p">${f}<button class="ic" data-do="dropdir" data-v="${f}" aria-label="${f} 빼기" title="빼기">${icon("x", 18)}</button></li>`)}</ul><button data-do="adddir">${icon("plus", 20)}폴더 추가</button></div></div>`;
}

const status = (s: FindStatus) => s.running ? s.toRead ? `내용 읽는 중 ${num(s.read)} / ${num(s.toRead)}. 읽은 만큼 검색됩니다.` : `파일 목록 만드는 중, ${num(s.files)}개` : `파일 ${num(s.files)}개, ${date(s.indexedAt)} 기준`;

function hitView(h: Hit): Html {
  const on = h.id === openId;
  return html`<li class="hit"><div class="hrow">${icon(EXT[h.ext] ?? "file", 28)}<button class="open" data-do="hit" data-v="${h.id}" aria-expanded="${on}"><b class="p">${h.name}</b><span class="why">${h.why.join(", ")}${h.cloud && ", 클라우드에만 있음"}</span></button><span class="sub">${date(h.date)}</span><span class="sz">${size(h.size)}</span>${showButton("hitshow", h.id)}</div>
    ${h.snippet && !on && html`<p class="snip sub">${h.snippet}</p>`}
    ${on && html`<div class="prev">${preview ? html`${preview.image && html`<img src="${preview.image}" alt="${h.name} 미리보기" loading="lazy">`}<div><p class="p sub">${h.path}</p>${preview.text ? html`<p class="body">${preview.text}</p>` : !preview.image && html`<p class="sub">미리보기 없음</p>`}</div>` : html`<p class="sub">미리보기 여는 중…</p>`}</div>`}</li>`;
}

function results(): Html {
  if (!text.trim()) return html`<div class="tries"><span class="sub">예</span>${TRY.map((t) => html`<button data-do="try" data-v="${t}">${t}</button>`)}</div>`;
  if (!found) return html`<p class="sub">찾는 중…</p>`;
  const partial = found.hits.length > 0 && !found.hits[0].all;
  return html`<div class="chips">${found.chips.map((c) => html`<button class="chip" data-do="chip" data-v="${c.id}" aria-label="${c.label} 조건 빼기" title="조건 빼기">${c.label}${icon("x", 16)}</button>`)}${off.length > 0 && html`<button class="link" data-do="unchip">뺀 조건 되돌리기</button>`}</div>
    ${found.hits.length ? html`<p class="sub" role="status">${partial ? "모두 맞는 파일은 없어 일부만 맞는 파일을 표시합니다. " : ""}${num(found.total)}개${found.total > found.hits.length && ` 중 ${found.hits.length}개`}</p><ul class="card hits">${found.hits.map(hitView)}</ul>`
      : html`<p role="status">맞는 파일이 없습니다. 위의 조건을 하나씩 눌러 빼 보십시오.${st && !st.settings.contents && " 문서 안의 글자로 찾으려면 설정에서 '문서 내용도 읽기'를 켜십시오."}</p>`}`;
}

export function findView(): Html {
  if (!st) return html`<header><h1>파일 찾기</h1></header>`;
  if (!st.ready) return html`<header><h1>파일 찾기</h1><p class="sub">'작년 여름에 받은 계약서 PDF'처럼 쓰면 찾아 줍니다.</p></header>
    ${st.error && html`<p class="notice">${st.error}</p>`}
    ${st.running ? html`<p id="fstat">${status(st)}</p><div class="end"><button data-do="fstop">중단</button></div>` : html`${options(st)}
      <dl class="card pad facts"><dt>저장</dt><dd>파일 이름, 날짜, 읽은 글자를 이 컴퓨터의 앱 폴더에 저장합니다. 설정에서 언제든 지울 수 있습니다.</dd><dt>전송</dt><dd>없음. 외부 AI를 쓰지 않습니다.</dd></dl>
      <div class="end"><button class="main" data-do="fstart">시작</button></div>`}`;
  return html`<header><h1>파일 찾기</h1></header>
    <label class="search">${icon("magnifying-glass")}<input id="q" type="text" value="${text}" aria-label="찾을 파일 설명" placeholder="언제, 어떤 종류, 무슨 내용인지 쓰기" autocomplete="off" spellcheck="false"></label>
    <div class="split fbar"><p class="sub" id="fstat">${status(st)}</p><span class="row">${st.running ? html`<button data-do="fstop">중단</button>` : html`<button data-do="fstart">새로 읽기</button>`}<button data-do="fset" aria-expanded="${setting}">${icon("gear-six", 20)}설정</button></span></div>
    ${st.error && html`<p class="notice">${st.error}</p>`}
    ${setting && html`${options(st)}<div class="split"><button class="link" data-do="forget">저장한 내용 모두 지우기</button><button class="main" data-do="fstart" ${attr(st.running, "disabled")}>적용</button></div>`}
    <div id="found">${results()}</div>`;
}

async function look() {
  const n = ++turn;
  if (!text.trim()) { found = null; patch("#found", results()); return; }
  const r = await api.search(text, off);
  if (n !== turn) return; // 더 늦게 친 검색어가 있으면 버린다.
  found = r;
  patch("#found", results());
}

let polling = false;
async function poll() {
  if (polling) return;
  polling = true;
  try {
    for (;;) {
      const was = st;
      st = await api.findStatus();
      if (was && (was.running !== st.running || was.ready !== st.ready)) { draw(); if (st.ready && text) void look(); } else main.querySelector("#fstat")?.replaceChildren(status(st));
      if (!st.running) break;
      await new Promise((r) => setTimeout(r, 500));
    }
  } finally { polling = false; }
}

async function begin() {
  setting = false;
  await api.findStart(set);
  st = await api.findStatus();
  draw(); void poll();
}

/** 화면을 처음 열 때 바뀐 파일만 조용히 다시 읽는다. */
export async function enter() {
  st = await api.findStatus();
  if (!fresh) { set = { ...st.settings, extra: [...st.settings.extra] }; fresh = true; if (st.ready && !st.running) { await begin(); main.querySelector<HTMLElement>("#q")?.focus(); return; } }
  draw(); main.querySelector<HTMLElement>("#q")?.focus();
  if (st.running) void poll();
}

main.addEventListener("input", (e) => {
  const q = e.target as HTMLInputElement;
  if (q.id !== "q") return;
  text = q.value; off = []; openId = 0;
  clearTimeout(wait);
  wait = window.setTimeout(() => void look().catch(() => toast("검색하지 못했습니다.")), 200);
});

export const actions: Actions = {
  opt: (v) => { set[v as "contents" | "ocr"] = !set[v as "contents" | "ocr"]; },
  adddir: async () => { const d = await api.pickFolder(); if (d && !set.extra.includes(d)) { set.extra.push(d); draw(); } },
  dropdir: (v) => { set.extra = set.extra.filter((x) => x !== v); if (st) st.folders = st.folders.filter((x) => x !== v); draw(); },
  fstart: begin, fstop: () => api.findStop(),
  fset: () => { setting = !setting; draw(); },
  forget: async () => {
    if (!await ask(html`<h2>저장한 내용을 모두 지울까요?</h2><p>파일 찾기가 저장한 이름, 날짜, 글자만 지웁니다. 파일은 그대로 있습니다.</p>`, "지우기")) return;
    await api.findForget(); st = await api.findStatus(); set = { contents: false, ocr: false, extra: [] }; found = null; text = ""; setting = false; draw();
  },
  try: async (v) => { text = v; off = []; openId = 0; main.querySelector<HTMLInputElement>("#q")!.value = v; await look(); },
  chip: async (v) => { off.push(v); await look(); },
  unchip: async () => { off = []; await look(); },
  hit: async (v) => {
    const id = Number(v);
    if (openId === id) { openId = 0; patch("#found", results()); return; }
    openId = id; preview = null; patch("#found", results());
    const p = await api.preview(id);
    if (openId === id) { preview = p; patch("#found", results()); }
  },
  hitshow: (v) => api.findShow(Number(v)),
};

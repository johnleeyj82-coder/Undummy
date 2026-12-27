import { api, type Check, type GameStatus, type Live, type Played, type Polite } from "./api";
import { type Actions, ask, attr, date, html, main, num, patch, size } from "./base";
import { Html, icon } from "./icons";

let st: GameStatus | null = null, checks: Check[] | null = null, programs: Polite[] = [], open = 0, more = false, draw = () => {};
export const setup = (d: () => void) => { draw = d; };
const W = 600, H = 72;

const span = (s: number) => s < 60 ? `${s}초` : s < 3600 ? `${Math.floor(s / 60)}분` : `${Math.floor(s / 3600)}시간 ${Math.floor((s % 3600) / 60)}분`;
const clock = (t: number) => new Date(t * 1000).toLocaleTimeString("ko-KR", { hour: "numeric", minute: "2-digit" });
const times = (p: Played) => p.stutters.length ? `버벅임 ${p.measured ? "" : "약 "}${num(p.stutters.length)}번` : "버벅임 없음";

const head = (s: GameStatus) => html`<h1>${s.live ? `${s.live.name} 실행 중` : s.settings.watch ? "게임을 기다리는 중" : "게임"}</h1><p class="sub">${s.settings.watch && !s.live ? "게임을 켜면 자동으로 시작합니다. 이 창은 닫아도 됩니다." : "게임이 버벅거리면 원인을 찾습니다. 게임 파일과 메모리는 읽거나 바꾸지 않습니다."}</p>`;

function options(s: GameStatus): Html {
  const g = s.settings, box = (k: string, on: boolean, t: string, d: string, dis = false) => html`<label class="opt"><input type="checkbox" data-do="gopt" data-v="${k}" ${attr(on, "checked")} ${attr(dis, "disabled")}><span><b>${t}</b><span class="sub">${d}</span></span></label>`;
  const picked = (e: string) => g.polite.some((p) => p.exe === e), shown = more ? programs : programs.slice(0, 6);
  return html`<div class="card pad opts">
      ${box("watch", g.watch, "버벅임 자동 진단", "게임이 켜지면 1초마다 재고, 끝나면 원인을 알립니다. 켜 두면 창을 닫아도 작업 표시줄 오른쪽 아래 아이콘으로 남습니다.")}
      ${box("frames", s.frames !== "off", "프레임까지 측정", s.frames === "asking" ? "Windows 권한 창에서 '예'를 누르십시오." : "몇 번, 얼마나 길게 멈췄는지 정확히 셉니다. 관리자 권한이 필요하고 Undummy를 끄면 같이 꺼집니다. 켜지 않으면 버벅임 횟수는 추정입니다. 게임에는 접근하지 않지만, 안티치트가 막으면 측정이 멈출 수 있습니다.", !g.watch)}
      ${s.framesError && html`<p class="notice">${s.framesError}</p>`}
      ${g.notGames.length > 0 && html`<div class="dirs"><b>게임이 아님으로 표시한 프로그램</b><ul>${g.notGames.map((e) => html`<li class="p">${e}<button class="ic" data-do="isgame" data-v="${e}" aria-label="${e} 표시 지우기" title="표시 지우기">${icon("x", 18)}</button></li>`)}</ul></div>`}</div>
    <h3>게임 모드<span class="sub">게임 중에만 적용하고 끝나면 원래대로 되돌림</span></h3>
    <div class="card pad opts">
      ${box("boost", g.boost, "게임 모드 사용", g.watch ? "아래에서 고른 것만 적용합니다. 어떤 프로그램도 끄지 않습니다." : "버벅임 자동 진단을 켜면 쓸 수 있습니다. 어떤 프로그램도 끄지 않습니다.", !g.watch)}
      ${g.boost && html`${box("power", g.power, "전원 계획을 고성능으로", "프로세서가 느려지지 않게 합니다. 전기를 더 씁니다.", !g.watch)}
        <fieldset class="dirs"><legend>게임에 양보할 프로그램</legend><p class="sub">고른 프로그램은 게임 중에 느려질 수 있습니다. 음성 채팅과 녹화 프로그램은 목록에 나오지 않습니다.</p>
          <div class="progs">${shown.map((p) => html`<label class="pick"><input type="checkbox" data-do="polite" data-v="${p.exe}" ${attr(picked(p.exe), "checked")} ${attr(!g.watch, "disabled")}><span class="p">${p.name}</span></label>`)}</div>
          ${!programs.length && html`<p class="sub">고를 수 있는 프로그램이 없습니다.</p>`}
          ${programs.length > 6 && html`<button class="link" data-do="moreprogs">${more ? "줄이기" : `${programs.length - 6}개 더 보기`}</button>`}</fieldset>`}</div>`;
}

function liveView(l: Live | null): Html {
  if (!l) return html``;
  const on = [l.power && "고성능 전원", l.polite.length > 0 && `양보 중: ${l.polite.join(", ")}`].filter(Boolean).join(". ");
  return html`<div class="card pad live"><dl><div><dt>시간</dt><dd>${span(l.secs)}</dd></div><div><dt>프레임</dt><dd>${l.fps == null ? "측정 안 함" : num(l.fps)}</dd></div><div><dt>버벅임</dt><dd>${num(l.stutters)}번</dd></div></dl>
    ${l.top && html`<p>지금까지 가장 많은 원인: ${l.top}</p>`}${on && html`<p class="sub">게임 모드 적용 중. ${on}</p>`}</div>`;
}

/** 초당 프레임 선과 버벅인 순간의 세로 표시. */
function chart(p: Played): Html {
  const known = p.line.filter((v): v is number => v != null), top = Math.max(...known, 1) * 1.1;
  const x = (i: number) => (i / Math.max(p.line.length - 1, 1)) * W, y = (v: number) => H - (v / top) * (H - 4);
  let d = "", pen = false;
  p.line.forEach((v, i) => { if (v == null) { pen = false; return; } d += `${pen ? "L" : "M"}${x(i).toFixed(1)},${y(v).toFixed(1)}`; pen = true; });
  const at = [...new Set(p.stutters.map((s) => ((s.t / Math.max(p.secs, 1)) * W).toFixed(0)))].slice(0, 300);
  return html`<figure class="fps"><svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img" aria-label="초당 프레임과 버벅인 순간">${at.map((a) => html`<path class="mark" d="M${a},0V${H}"/>`)}${d && html`<path class="line" d="${d}"/>`}</svg>
    <figcaption class="split sub"><span>시작</span><span class="row">${d && html`<span><i class="k1"></i>초당 프레임, 최고 ${num(top / 1.1)}</span>`}${at.length > 0 && html`<span><i class="k2"></i>버벅인 순간</span>`}</span><span>${span(p.secs)}</span></figcaption></figure>`;
}

function played(p: Played): Html {
  const on = open === p.id, facts = [p.fps != null && `평균 ${num(p.fps)}프레임`, p.low != null && `느린 1%는 ${num(p.low)}프레임`, p.memPeak > 0 && `메모리 최고 ${Math.round(p.memPeak)}%${p.memTotal ? ` (${size(p.memTotal)})` : ""}`, p.boosted && "게임 모드 사용"].filter(Boolean).join(", ");
  return html`<section class="find"><div class="top"><h2>${p.name}</h2><span class="sub">${date(p.at)} ${clock(p.at)}, ${span(p.secs)}</span><b class="gb">${times(p)}</b></div>
    ${p.findings[0] ? html`<p>가장 많은 원인: ${p.findings[0].title}</p>` : html`<p>눈에 띄게 멈춘 순간이 없었습니다.</p>`}
    <button class="link" data-do="played" data-v="${p.id}" aria-expanded="${on}">${on ? "접기" : p.findings.length ? "원인과 해결 방법 보기" : "자세히 보기"}</button>
    ${on && html`<p class="sub">${facts}</p>${(p.fps != null || p.stutters.length > 0) && chart(p)}
      <ol class="causes">${p.findings.map((f) => html`<li><div class="top"><b>${f.title}</b><span class="sub">${num(f.count)}번</span><span class="grade ${f.sure ? "" : "guess"}">${f.sure ? "확인된 원인" : "추정"}</span></div><p class="sub">${f.detail}</p>${f.todo.length > 0 && html`<ul>${f.todo.map((t) => html`<li>${t}</li>`)}</ul>`}</li>`)}</ol>
      ${!p.known && html`<button class="link" data-do="notgame" data-v="${p.exe}">${p.name}: 게임이 아님으로 표시</button>`}`}</section>`;
}

const past = (s: GameStatus) => s.played.length ? html`<div class="card">${s.played.map(played)}</div>` : html`<p class="sub">1분 넘게 게임하면 여기에 결과가 남습니다.</p>`;

const checkList = () => !checks ? html`<p class="sub">읽는 중</p>` : checks.length ? html`${checks.map((c) => html`<li>${icon(c.ok ? "check-circle" : "warning-circle", 24)}<span><b>${c.title}</b><span class="sub">${c.detail}</span></span>${c.open && html`<button data-do="windows" data-v="${c.open}">Windows 설정 열기</button>`}</li>`)}` : html`<li><span class="sub">확인 불가</span></li>`;

export function gameView(): Html {
  if (!st) return html`<header><h1>게임</h1></header>`;
  return html`<header id="ghead">${head(st)}</header><div id="glive">${liveView(st.live)}</div>
    <div id="gopts">${options(st)}</div>
    <div class="split"><h3>지난 게임</h3>${st.played.length > 0 && html`<button class="link" data-do="gforget">기록 지우기</button>`}</div><div id="gpast">${past(st)}</div>
    <h3>게임 전 점검</h3><ul class="card pad checks" id="gchecks">${checkList()}</ul>`;
}

export async function tick() {
  const n = st?.played.length;
  st = await api.game();
  if (n !== st.played.length) return draw();
  patch("#ghead", head(st)); patch("#glive", liveView(st.live)); patch("#gopts", options(st)); patch("#gpast", past(st));
}
export async function enter() {
  [st, programs] = await Promise.all([api.game(), api.gamePrograms()]);
  open ||= st.played[0]?.id ?? 0;
  draw();
  checks = await api.gameChecks();
  patch("#gchecks", checkList());
}

async function change(edit: (s: GameStatus["settings"]) => void) {
  if (!st) return;
  const s = structuredClone(st.settings);
  edit(s);
  await api.gameSet(s);
  await tick();
}
export const actions: Actions = {
  gopt: (v, el) => v === "frames" ? api.gameFrames(el.checked).then(tick) : change((s) => { s[v as "watch" | "boost" | "power"] = el.checked; }),
  polite: (v, el) => change((s) => { s.polite = s.polite.filter((p) => p.exe !== v); if (el.checked) s.polite.push(programs.find((p) => p.exe === v)!); }),
  moreprogs: () => { more = !more; patch("#gopts", options(st!)); },
  played: (v) => { open = open === Number(v) ? 0 : Number(v); patch("#gpast", past(st!)); main.querySelector<HTMLElement>(`[data-do=played][data-v="${v}"]`)?.focus({ preventScroll: true }); },
  notgame: (v) => change((s) => { if (!s.notGames.includes(v)) s.notGames.push(v); }),
  isgame: (v) => change((s) => { s.notGames = s.notGames.filter((e) => e !== v); }),
  gforget: async () => { if (await ask(html`<h2>게임 기록을 지웁니다</h2><p>지난 게임 ${st!.played.length}개의 측정 결과가 사라집니다. 게임 파일은 그대로입니다.</p>`, "지우기")) { await api.gameForget(); await tick(); } },
};

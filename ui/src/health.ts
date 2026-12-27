import { api, type App, type Health, type Startup } from "./api";
import { type Actions, html, main, num, patch, size } from "./base";
import { Html, icon } from "./icons";

let last: Health | null = null, startups: Startup[] | null = null, by: "mem" | "cpu" | "gpu" = "mem", all = false;
const W = 600, H = 56;

const summary = (h: Health) => !h.ready ? "상태를 재는 중" : h.issues[0]?.title ?? "느려질 원인이 없습니다";

/** 홈에 넣는 한 줄 상태. */
export const statusLine = () => last?.ready ? html`<button class="status" data-do="tab" data-v="health">${icon(last.issues.length ? "warning-circle" : "check-circle", 22)}<span>${summary(last)}</span></button>` : "";

const METERS = [["cpu", "cpu", "프로세서"], ["mem", "memory", "메모리"], ["disk", "hard-drive", "디스크"], ["gpu", "graphics-card", "그래픽"]] as const;
type Key = (typeof METERS)[number][0];

function line(v: (number | null)[]): Html {
  const n = 150, x = (i: number) => ((n - v.length + i) / (n - 1)) * W, y = (p: number) => H - 2 - (p / 100) * (H - 4);
  const pts = v.flatMap((p, i) => p == null ? [] : [`${x(i).toFixed(1)},${y(p).toFixed(1)}`]);
  if (pts.length < 2) return html``;
  return html`<path class="area" d="M${pts[0].split(",")[0]},${H}L${pts.join("L")}L${W},${H}Z"/><path class="line" d="M${pts.join("L")}"/>`;
}

function meters(h: Health): Html {
  return html`${METERS.map(([k, ic, name]) => {
    const v = h[k], now = v.at(-1);
    const note = k === "mem" && h.memTotal ? `${size(h.memTotal)} 중 ${size(h.memUsed!)}` : k === "gpu" && h.gpuTemp ? `${h.gpuTemp}°C` : "";
    return html`<div class="meter"><span class="what">${icon(ic, 24)}<span>${name}<span class="sub">${note}</span></span></span>${now == null ? html`<span class="sub">확인 불가</span>` : html`<svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" role="img" aria-label="${name} 최근 5분" data-key="${k}">${line(v)}</svg>`}<b class="now">${now == null ? "" : `${Math.round(now)}%`}</b></div>`;
  })}<p class="sub">최근 5분, 2초마다 측정. 프로세서 온도는 관리자 권한 없이 읽을 수 없어 확인 불가입니다.${!h.gpuTemp && " 그래픽 온도도 확인 불가입니다."}</p>`;
}

function issues(h: Health): Html {
  if (!h.ready) return html`<p class="sub">30초 동안 잰 뒤에 판단합니다. 잠깐 튀는 값은 원인으로 보지 않습니다.</p>`;
  if (!h.issues.length) return html`<p>최근 1분 동안 프로세서, 메모리, 디스크에 여유가 있었습니다. 느려졌을 때 이 화면을 여십시오.</p>`;
  const act: Record<string, Html> = {
    space: html`<button data-do="tab" data-v="clean">용량 정리</button>`, startup: html`<button data-do="windows" data-v="startup">Windows 설정 열기</button>`,
    mem: html`<button data-do="windows" data-v="tasks">작업 관리자 열기</button>`, cpu: html`<button data-do="windows" data-v="tasks">작업 관리자 열기</button>`,
  };
  return html`<div class="card">${h.issues.map((i) => html`<section class="find"><div class="top"><h2>${i.title}</h2><span class="grade ${i.sure ? "" : "guess"}">${i.sure ? "확인된 원인" : "추정"}</span></div><p class="sub">${i.detail}</p><div class="split"><p>${i.todo}</p>${act[i.id] ?? ""}</div></section>`)}</div>`;
}

const value = (a: App) => by === "mem" ? a.mem : a[by];
function apps(h: Health): Html {
  const list = h.apps.filter((a) => value(a) > (by === "mem" ? 0 : 0.05)).sort((a, b) => value(b) - value(a)).slice(0, 8);
  const top = by === "mem" ? Math.max(value(list[0] ?? { mem: 1 } as App), 1) : 100;
  return list.length ? html`${list.map((a) => html`<li><span class="p">${a.name}${a.system && html` <span class="sub">Windows</span>`}${a.count > 1 && html` <span class="sub">${a.count}개</span>`}</span><span class="amt"><i style="transform:scaleX(${Math.min(value(a) / top, 1).toFixed(3)})"></i></span><b>${by === "mem" ? size(a.mem) : `${value(a).toFixed(1)}%`}</b></li>`)}`
    : html`<li><span class="sub">${h[by].at(-1) == null ? "확인 불가" : "쓰고 있는 프로그램 없음"}</span></li>`;
}

function startupList(): Html {
  if (!startups) return html`<p class="sub">읽는 중</p>`;
  const on = startups.filter((s) => s.on), shown = all ? startups : on;
  return html`<ul class="starts">${shown.map((s) => html`<li><span class="p">${s.name}</span><span class="${s.on ? "" : "sub"}">${s.on ? "켜짐" : "꺼짐"}</span></li>`)}</ul>${!shown.length && html`<p>켜진 시작 프로그램이 없습니다.</p>`}
    ${startups.length > on.length && html`<button class="link" data-do="allstart">${all ? "꺼진 항목 숨기기" : `꺼진 항목 ${num(startups.length - on.length)}개 보기`}</button>`}`;
}

const head = (h: Health | null) => html`<h1>${h?.ready && h.issues.length ? `느려질 수 있는 원인 ${h.issues.length}개` : h ? summary(h) : "상태를 재는 중"}</h1><p class="sub">${h?.uptime ? `켜진 지 ${h.uptime >= 86400 ? `${Math.floor(h.uptime / 86400)}일` : h.uptime >= 3600 ? `${Math.floor(h.uptime / 3600)}시간` : `${Math.floor(h.uptime / 60)}분`}. ` : ""}Undummy는 프로그램을 끄지 않습니다.</p>`;

export function healthView(): Html {
  const sort = (k: typeof by, t: string) => html`<button data-do="by" data-v="${k}" aria-pressed="${by === k}">${t}</button>`;
  return html`<header id="hhead">${head(last)}</header><div id="hissues">${last && issues(last)}</div>
    <h3>사용량</h3><div class="card pad" id="hmeters">${last ? meters(last) : html`<p class="sub">측정 중</p>`}</div>
    <div class="split"><h3>많이 쓰는 프로그램<span class="sub">최근 1분 평균</span></h3><div class="seg" role="group" aria-label="정렬 기준">${sort("mem", "메모리")}${sort("cpu", "프로세서")}${sort("gpu", "그래픽")}</div></div>
    <ul class="card pad apps" id="happs">${last && apps(last)}</ul>
    <div class="split"><h3>시작 프로그램<span class="sub">Windows를 켤 때 같이 실행됨</span></h3><button data-do="windows" data-v="startup">Windows 설정에서 끄기</button></div>
    <div class="card pad" id="hstart">${startupList()}</div>`;
}

export async function tick(full: boolean) {
  last = await api.health(full);
  if (!full) return;
  patch("#hhead", head(last)); patch("#hissues", issues(last)); patch("#happs", apps(last));
  if (!main.querySelector("#hmeters:hover")) patch("#hmeters", meters(last));
}
export async function loadStartups() { startups = await api.startups(); patch("#hstart", startupList()); }

/** 그래프 위에 마우스를 두면 그때의 값을 보여 준다. */
main.addEventListener("pointermove", (e) => {
  const svg = (e.target as Element).closest?.<SVGSVGElement>("svg[data-key]");
  if (!svg || !last) return;
  const v = last[svg.dataset.key as Key], b = svg.getBoundingClientRect(), i = Math.round(((e.clientX - b.left) / b.width) * 149) - (150 - v.length);
  const p = v[i], ago = (v.length - 1 - i) * last.every, out = svg.parentElement!.querySelector(".now")!;
  out.innerHTML = p == null ? "" : html`${Math.round(p)}%<span class="sub">${ago ? `${ago >= 60 ? `${Math.floor(ago / 60)}분 ` : ""}${ago % 60}초 전` : "지금"}</span>`.s;
});

export const actions: Actions = {
  by: (v) => { by = v as typeof by; main.querySelectorAll<HTMLElement>("[data-do=by]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.v === v))); if (last) patch("#happs", apps(last)); },
  allstart: () => { all = !all; patch("#hstart", startupList()); },
  windows: (v) => api.openWindows(v as "startup" | "tasks"),
};

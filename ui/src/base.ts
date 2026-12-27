import type { Grade } from "./api";
import { Html, icon } from "./icons";

export const $ = <T extends HTMLElement>(s: string) => document.querySelector<T>(s)!;
export const main = $("#main");
const say = $("#say"), dialog = $<HTMLDialogElement>("#ask");

/** 넣는 값은 모두 글자로 처리한다. 파일 이름에 든 태그가 실행되지 않는다. */
export function html(parts: TemplateStringsArray, ...vals: unknown[]): Html {
  const put = (v: unknown): string => v instanceof Html ? v.s : Array.isArray(v) ? v.map(put).join("") : v == null || v === false ? ""
    : String(v).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
  return new Html(parts.reduce((s, p, i) => s + put(vals[i - 1]) + p));
}
export const attr = (on: unknown, name: string) => on ? new Html(name) : "";

export const num = (n: number) => Math.round(n).toLocaleString("ko-KR");
export function size(b: number): string {
  if (b >= 2 ** 30) return `${(b / 2 ** 30).toFixed(1)}GB`;
  if (b >= 2 ** 20) return `${Math.round(b / 2 ** 20)}MB`;
  return b >= 1024 ? `${Math.round(b / 1024)}KB` : `${b}B`;
}
export const date = (t: number | null) => t ? new Date(t * 1000).toLocaleDateString("ko-KR") : "";
export const time = (ms: number) => { const s = Math.floor(ms / 1000); return s < 60 ? `${s}초` : `${Math.floor(s / 60)}분 ${s % 60}초`; };

const GRADE = { safe: ["check-circle", "안전"], check: ["warning-circle", "확인 필요"], keep: ["lock-simple", "삭제 금지"] } as const;
export const grade = (g: Grade) => html`<span class="grade ${g}">${icon(GRADE[g][0], 20)}${GRADE[g][1]}</span>`;
export const showButton = (act: string, v: string | number) => html`<button class="ic" data-do="${act}" data-v="${v}" aria-label="폴더에서 보기" title="폴더에서 보기">${icon("folder-open", 20)}</button>`;

let timer = 0;
export function toast(t: string) { say.textContent = t; clearTimeout(timer); timer = window.setTimeout(() => (say.textContent = ""), 4000); }

/** 확인 창. 처음 초점은 항상 취소에 둔다. 확인을 누르면 true. */
export function ask(body: Html, yes: string, danger = true): Promise<boolean> {
  dialog.innerHTML = html`<form method="dialog">${body}<div class="end"><button value="no" autofocus>취소</button><button value="yes" class="${danger ? "danger" : "main"}">${yes}</button></div></form>`.s;
  dialog.querySelector("h2")!.id = "asktitle";
  dialog.returnValue = "no";
  dialog.showModal();
  return new Promise((ok) => dialog.addEventListener("close", () => ok(dialog.returnValue === "yes"), { once: true }));
}

/** 바뀐 부분만 고쳐서 키보드 위치와 스크롤을 지킨다. */
export function patch(sel: string, h: Html) {
  const e = main.querySelector<HTMLElement & { was?: string }>(sel);
  if (!e || e.was === h.s) return;
  const a = document.activeElement as HTMLElement | null, d = e.contains(a) ? a?.dataset.do : undefined, v = a?.dataset.v;
  e.was = h.s;
  e.innerHTML = h.s;
  if (d) [...e.querySelectorAll<HTMLElement>(`[data-do="${d}"]`)].find((x) => x.dataset.v === v)?.focus({ preventScroll: true });
}

export type Actions = Record<string, (v: string, el: HTMLInputElement) => unknown>;

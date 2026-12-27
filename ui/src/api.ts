import { invoke, isTauri } from "@tauri-apps/api/core";

export type Drive = { root: string; label: string; total: number; free: number; system: boolean };
export type Grade = "safe" | "check" | "keep";
export type Item = { path: string; size: number; changed: number | null; group: number | null; keep: boolean; cloud: boolean };
export type Finding = { id: string; grade: Grade; icon: string; title: string; what: string; why: string; effect: string; size: number; count: number; counted: boolean; guess: boolean; items: Item[] };
export type Zone = { id: string; name: string; size: number; dust: number; locked: boolean; path: string | null; note: string };
export type Report = { drive: Drive; zones: Zone[]; findings: Finding[]; safe: number; check: number; files: number; bytes: number; denied: number; elapsedMs: number; compareSkipped: boolean };
export type DirRow = { name: string; path: string; size: number; files: number; dir: boolean };
export type DirView = { path: string; parent: string | null; size: number; rows: DirRow[]; rest: number };
export type Stage = { id: string; title: string; unit: "count" | "bytes"; state: "wait" | "run" | "done" | "skip"; done: number; total: number; pct: number };
export type Progress = { phase: "idle" | "scan" | "done"; pct: number; stages: Stage[]; files: number; bytes: number; path: string; elapsedMs: number; cancelled: boolean; error: string | null };
export type Spec = { icon: string; label: string; value: string | null; detail: string };
export type Pick = { finding: string; paths: string[] | null };
export type Target = { path: string; size: number; files: number; cloud: boolean };
export type Part = { id: string; title: string; grade: Grade; what: string; effect: string; size: number; files: number; targets: Target[] };
export type Plan = { token: number; parts: Part[]; size: number; files: number; cloud: boolean; room: number; fits: boolean; leftOut: [string, string][] };
export type Work = { running: boolean; done: number; total: number; path: string };
export type Outcome = { size: number; files: number; skipped: [string, string][]; cancelled: boolean };
export type Entry = { path: string; size: number; files: number; title: string; state: "waiting" | "sent" | "restored" | "gone" | "skipped" };
export type Past = { id: number; at: number; ended: number; drive: string; items: Entry[] };
export type Bin = { root: string; size: number; count: number };
export type App = { exe: string; name: string; cpu: number; mem: number; gpu: number; io: number; count: number; system: boolean };
export type Issue = { id: string; sure: boolean; title: string; detail: string; todo: string };
type Line = (number | null)[];
export type Health = { ready: boolean; every: number; cpu: Line; mem: Line; disk: Line; gpu: Line; memUsed: number | null; memTotal: number | null; gpuTemp: number | null; uptime: number | null; apps: App[]; issues: Issue[] };
export type Startup = { name: string; on: boolean };
export type Settings = { contents: boolean; ocr: boolean; extra: string[] };
export type FindStatus = { running: boolean; ready: boolean; files: number; read: number; toRead: number; path: string; indexedAt: number | null; settings: Settings; folders: string[]; ocrAvailable: boolean; error: string | null };
export type Chip = { id: string; what: "word" | "kind" | "date" | "folder" | "size"; label: string };
export type Hit = { id: number; name: string; path: string; ext: string; size: number; date: number; cloud: boolean; all: boolean; why: string[]; snippet: string | null };
export type Found = { chips: Chip[]; hits: Hit[]; total: number };
export type Preview = { text: string | null; image: string | null };
export type Polite = { exe: string; name: string };
export type GameSettings = { watch: boolean; boost: boolean; power: boolean; polite: Polite[]; notGames: string[] };
export type Played = { id: number; exe: string; name: string; at: number; secs: number; measured: boolean; fps: number | null; low: number | null; line: (number | null)[]; stutters: { t: number; ms: number | null; cause: string; who: string | null }[]; memPeak: number; memTotal: number; boosted: boolean; known: boolean; findings: { cause: string; count: number; sure: boolean; title: string; detail: string; todo: string[] }[] };
export type Live = { exe: string; name: string; secs: number; fps: number | null; stutters: number; top: string | null; power: boolean; polite: string[] };
export type GameStatus = { settings: GameSettings; live: Live | null; frames: "off" | "asking" | "on"; framesError: string | null; played: Played[] };
export type Check = { ok: boolean; title: string; detail: string; open: string | null };

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (import.meta.env.DEV && !isTauri()) return (await import("./mock")).mock(cmd, args) as T;
  return invoke<T>(cmd, args);
}

export const api = {
  drives: () => call<Drive[]>("drives"),
  start: (root: string) => call<boolean>("start", { root }),
  progress: () => call<Progress>("progress"),
  cancel: () => call<void>("cancel"),
  skipCompare: () => call<void>("skip_compare"),
  report: () => call<Report | null>("report"),
  children: (path: string) => call<DirView | null>("children", { path }),
  computer: () => call<Spec[]>("computer"),
  show: (path: string) => call<void>("show", { path }),
  plan: (picks: Pick[]) => call<Plan>("plan", { picks }),
  send: (token: number) => call<Outcome>("send", { token }),
  work: () => call<Work>("work"),
  stopWork: () => call<void>("stop_work"),
  history: () => call<Past[]>("history"),
  restore: (id: number, paths: string[] | null) => call<Outcome>("restore", { id, paths }),
  bins: () => call<Bin[]>("bins"),
  emptyBin: (b: Bin) => call<void>("empty_bin", { ...b }),
  health: (full: boolean) => call<Health>("health", { full }),
  startups: () => call<Startup[]>("startups"),
  openWindows: (what: string) => call<void>("open_windows", { what }),
  findStatus: () => call<FindStatus>("find_status"),
  findStart: (settings: Settings) => call<boolean>("find_start", { settings }),
  findStop: () => call<void>("find_stop"),
  findForget: () => call<void>("find_forget"),
  search: (text: string, off: string[]) => call<Found>("find_search", { text, off }),
  preview: (id: number) => call<Preview>("find_preview", { id }),
  findShow: (id: number) => call<void>("find_show", { id }),
  game: () => call<GameStatus>("game_status"),
  gameSet: (settings: GameSettings) => call<void>("game_set", { settings }),
  gameFrames: (on: boolean) => call<void>("game_frames", { on }),
  gameChecks: () => call<Check[]>("game_checks"),
  gameForget: () => call<void>("game_forget"),
  gamePrograms: () => call<Polite[]>("game_programs"),
  pickFolder: () => call<string | null>("pick_folder"),
};

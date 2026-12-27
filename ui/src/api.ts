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
};

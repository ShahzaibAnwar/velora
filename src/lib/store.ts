import { create } from "zustand";

import type { DownloadRecord, EngineEvent, ProgressUpdate, Settings, Stats, Update, WhenDone } from "@/types/engine";

export type View =
  | "dashboard"
  | "all"
  | "downloading"
  | "completed"
  | "queued"
  | "scheduled"
  | "failed"
  | "categories"
  | "browser"
  | "history"
  | "settings";

export interface AddPrefill {
  url?: string;
  urls?: string[];
  referrer?: string | null;
  fileName?: string | null;
  /** Set for links sent by a browser, which waits to hear whether the user added it. */
  browserId?: string;
}

export interface Notice {
  id: string;
  kind: "completed" | "failed" | "mismatch";
  title: string;
  at: number;
  downloadId: string;
}

interface State {
  ready: boolean;
  downloads: Record<string, DownloadRecord>;
  progress: Record<string, ProgressUpdate>;
  totalSpeed: number;
  stats: Stats | null;
  settings: Settings | null;
  queuePaused: boolean;
  whenDone: WhenDone;
  update: Update | null;
  updateOpen: boolean;
  view: View;
  categoryFilter: string | null;
  search: string;
  selectedId: string | null;
  /** Downloads picked for a bulk action. */
  selection: ReadonlySet<string>;
  /** The list on screen, in order; Shift+click and Ctrl+A work on it. */
  visibleIds: string[];
  addOpen: boolean;
  addPrefill: AddPrefill | null;
  /** Links that arrived while the dialog was open; each gets its turn. */
  addQueue: AddPrefill[];
  notices: Notice[];
  unreadNotices: number;
  /** Ids that just completed, for the one-off success animation. */
  justCompleted: Record<string, number>;

  setAll: (list: DownloadRecord[]) => void;
  applyEvent: (e: EngineEvent) => void;
  setStats: (s: Stats) => void;
  setSettings: (s: Settings) => void;
  setView: (v: View, categoryFilter?: string | null) => void;
  setSearch: (s: string) => void;
  select: (id: string | null) => void;
  toggleSelected: (id: string) => void;
  /** Select everything between the last picked download and `id`. */
  selectRange: (id: string) => void;
  setSelection: (ids: Iterable<string>) => void;
  setVisible: (ids: string[]) => void;
  openAdd: (prefill?: AddPrefill | null) => void;
  closeAdd: () => void;
  markNoticesRead: () => void;
  clearNotices: () => void;
}

export const useStore = create<State>((set) => ({
  ready: false,
  downloads: {},
  progress: {},
  totalSpeed: 0,
  stats: null,
  settings: null,
  queuePaused: false,
  update: null,
  updateOpen: false,
  whenDone: { action: "nothing", secondsLeft: null },
  view: "dashboard",
  categoryFilter: null,
  search: "",
  selectedId: null,
  selection: new Set(),
  visibleIds: [],
  addOpen: false,
  addPrefill: null,
  addQueue: [],
  notices: [],
  unreadNotices: 0,
  justCompleted: {},

  setAll: (list) => set({ downloads: Object.fromEntries(list.map((r) => [r.id, r])), ready: true }),

  applyEvent: (e) =>
    set((s) => {
      switch (e.type) {
        case "upserted": {
          const prev = s.downloads[e.record.id];
          const downloads = { ...s.downloads, [e.record.id]: e.record };
          let progress = s.progress;
          if (prev && prev.status !== e.record.status && !["probing", "downloading", "verifying"].includes(e.record.status)) {
            progress = { ...s.progress };
            delete progress[e.record.id];
          }
          return { downloads, progress };
        }
        case "removed": {
          const downloads = { ...s.downloads };
          const progress = { ...s.progress };
          for (const id of e.ids) {
            delete downloads[id];
            delete progress[id];
          }
          return {
            downloads,
            progress,
            selectedId: s.selectedId && e.ids.includes(s.selectedId) ? null : s.selectedId,
            selection: new Set([...s.selection].filter((id) => !e.ids.includes(id))),
          };
        }
        case "progress": {
          const progress: Record<string, ProgressUpdate> = {};
          for (const p of e.items) progress[p.id] = p;
          return { progress, totalSpeed: e.totalSpeed };
        }
        case "completed": {
          const notice: Notice = { id: `${e.record.id}-c`, kind: e.record.checksumState === "mismatch" ? "mismatch" : "completed", title: e.record.fileName, at: Date.now(), downloadId: e.record.id };
          return {
            notices: [notice, ...s.notices].slice(0, 30),
            unreadNotices: s.unreadNotices + 1,
            justCompleted: e.record.checksumState === "mismatch" ? s.justCompleted : { ...s.justCompleted, [e.record.id]: Date.now() },
          };
        }
        case "failed": {
          const notice: Notice = { id: `${e.record.id}-f-${Date.now()}`, kind: "failed", title: e.record.fileName, at: Date.now(), downloadId: e.record.id };
          return { notices: [notice, ...s.notices].slice(0, 30), unreadNotices: s.unreadNotices + 1 };
        }
        case "queueState":
          return { queuePaused: e.paused };
      }
    }),

  setStats: (stats) => set({ stats, queuePaused: stats.queuePaused }),
  setSettings: (settings) => set({ settings }),
  setView: (view, categoryFilter = null) => set({ view, categoryFilter, selectedId: null, selection: new Set() }),
  setSearch: (search) => set({ search }),
  select: (selectedId) => set({ selectedId }),
  toggleSelected: (id) =>
    set((s) => {
      const selection = new Set(s.selection);
      // A Set keeps insertion order, so the last entry is where a Shift+click starts.
      if (!selection.delete(id)) selection.add(id);
      return { selection };
    }),
  selectRange: (id) =>
    set((s) => {
      const from = s.visibleIds.indexOf([...s.selection].at(-1) ?? s.selectedId ?? id);
      const to = s.visibleIds.indexOf(id);
      if (from < 0 || to < 0) return { selection: new Set([...s.selection, id]) };
      const range = s.visibleIds.slice(Math.min(from, to), Math.max(from, to) + 1);
      // Keep the starting point last, so another Shift+click adjusts the same range.
      const anchor = s.visibleIds[from];
      return { selection: new Set([...s.selection, ...range].filter((x) => x !== anchor).concat(anchor)) };
    }),
  setSelection: (ids) => set({ selection: new Set(ids) }),
  setVisible: (visibleIds) =>
    set((s) => ({ visibleIds, selection: [...s.selection].every((id) => visibleIds.includes(id)) ? s.selection : new Set([...s.selection].filter((id) => visibleIds.includes(id))) })),
  openAdd: (prefill = null) =>
    set((s) => {
      if (!s.addOpen) return { addOpen: true, addPrefill: prefill };
      return prefill ? { addQueue: [...s.addQueue, prefill] } : {};
    }),
  closeAdd: () =>
    set((s) => {
      const [next, ...rest] = s.addQueue;
      return next ? { addPrefill: next, addQueue: rest } : { addOpen: false, addPrefill: null };
    }),
  markNoticesRead: () => set({ unreadNotices: 0 }),
  clearNotices: () => set({ notices: [], unreadNotices: 0 }),
}));

export const viewTitles: Record<View, string> = {
  dashboard: "Dashboard",
  all: "All downloads",
  downloading: "Downloading",
  completed: "Completed",
  queued: "Queue",
  scheduled: "Scheduled",
  failed: "Failed",
  categories: "Categories",
  browser: "Browser integration",
  history: "History",
  settings: "Settings",
};

export function matchesView(r: DownloadRecord, view: View): boolean {
  switch (view) {
    case "downloading":
      return ["probing", "downloading", "verifying", "paused"].includes(r.status);
    case "completed":
      return r.status === "completed";
    case "queued":
      return r.status === "queued";
    case "scheduled":
      return r.status === "scheduled";
    case "failed":
      return r.status === "failed" || r.status === "cancelled";
    default:
      return true;
  }
}

export function matchesSearch(r: DownloadRecord, q: string): boolean {
  if (!q) return true;
  const needle = q.toLowerCase();
  return r.fileName.toLowerCase().includes(needle) || r.url.toLowerCase().includes(needle);
}

import { create } from "zustand";

import { api, toError } from "@/lib/api";
import { toast } from "@/lib/toast";
import { isRunning, type Category, type DownloadRecord, type Priority } from "@/types/engine";

/** Run an engine action and turn failures into a readable toast. */
export async function attempt<T>(failTitle: string, fn: () => Promise<T>): Promise<T | undefined> {
  try {
    return await fn();
  } catch (e) {
    toast.error(failTitle, toError(e).message);
    return undefined;
  }
}

export const actions = {
  pause: (id: string) => attempt("Couldn't pause", () => api.pause(id)),
  resume: (id: string) => attempt("Couldn't start the download", () => api.resume(id)),
  restart: (id: string) => attempt("Couldn't restart", () => api.restart(id)),
  cancel: (id: string) => attempt("Couldn't cancel", () => api.cancel(id)),
  remove: (ids: string[]) => attempt("Couldn't remove", () => api.remove(ids)),
  openFile: (id: string) => attempt("Couldn't open the file", () => api.openFile(id)),
  showInFolder: (id: string) => attempt("Couldn't open the folder", () => api.showInFolder(id)),
  setPriority: (id: string, p: Priority) => attempt("Couldn't change priority", () => api.setPriority(id, p)),
  setCategory: async (id: string, c: Category) => {
    const r = await attempt("Couldn't move the download", () => api.setCategory(id, c));
    if (r) toast.success("Moved", r.status === "completed" ? `Now in ${r.destDir}` : undefined);
  },
  copyUrl: async (r: DownloadRecord) => {
    const ok = await attempt("Couldn't copy", () => api.setClipboard(r.url));
    if (ok !== undefined) toast.success("Link copied");
  },
  pauseAll: () => attempt("Couldn't pause all", () => api.pauseAll()),
  resumeAll: () => attempt("Couldn't resume", () => api.resumeAll()),
};

interface ClearState {
  records: DownloadRecord[] | null;
  /** Also move finished files to the Recycle Bin. */
  files: boolean;
  ask: (records: DownloadRecord[], files?: boolean) => void;
  close: () => void;
}

/** Confirmation for removing several entries at once; see `ClearDialog`. */
export const useClearDialog = create<ClearState>((set) => ({
  records: null,
  files: false,
  ask: (records, files = false) => set({ records, files }),
  close: () => set({ records: null }),
}));

/** Entries whose removal deletes data they could still continue from. */
export const withPartialData = (records: DownloadRecord[]) => records.filter((r) => r.status !== "completed" && r.downloaded > 0 && !r.keepFiles);

export async function clearRecords(records: DownloadRecord[]) {
  const partial = withPartialData(records).length;
  const ok = await attempt("Couldn't clear the list", () => api.remove(records.map((r) => r.id)));
  if (ok === undefined) return;
  toast.success(
    `Removed ${records.length} item${records.length === 1 ? "" : "s"}`,
    partial ? "Partial data was deleted. Finished files were not touched." : "Files on disk were not touched.",
  );
}

const things = (n: number) => `${n} download${n === 1 ? "" : "s"}`;

/** Run `fn` for each record and report once, however many there are. */
async function forEach(records: DownloadRecord[], done: string, failed: string, fn: (r: DownloadRecord) => Promise<unknown>) {
  let ok = 0;
  let reason = "";
  for (const r of records) {
    try {
      await fn(r);
      ok++;
    } catch (e) {
      reason ||= `${r.fileName}: ${toError(e).message}`;
    }
  }
  if (ok) toast.success(`${done} ${things(ok)}`);
  if (reason) toast.error(`${failed} ${things(records.length - ok)}`, reason);
}

export const canPause = (r: DownloadRecord) => isRunning(r.status) || r.status === "queued" || r.status === "scheduled";
export const canStart = (r: DownloadRecord) => ["paused", "scheduled", "failed", "cancelled"].includes(r.status);

/** Actions on several downloads. Each applies to the ones it makes sense for. */
export const bulk = {
  pause: (records: DownloadRecord[]) => forEach(records.filter(canPause), "Paused", "Couldn't pause", (r) => api.pause(r.id)),
  /** Through the queue, so fifty retries don't all start at once. */
  start: async (records: DownloadRecord[]) => {
    const n = await attempt("Couldn't start the downloads", () => api.enqueue(records.filter(canStart).map((r) => r.id)));
    if (n) toast.success(`Queued ${things(n)}`, "They start as slots become free.");
  },
  move: (records: DownloadRecord[], c: Category) =>
    forEach(records.filter((r) => !isRunning(r.status) && r.category !== c), "Moved", "Couldn't move", (r) => api.setCategory(r.id, c)),
  /** Finished files go to the Recycle Bin; unfinished downloads are removed with their data. */
  deleteFiles: (records: DownloadRecord[]) =>
    forEach(records, "Deleted", "Couldn't delete", (r) => (r.status === "completed" ? api.deleteFile(r.id) : api.remove([r.id]))),
};

export type DialogKind = "rename" | "delete" | "limit" | "schedule" | "checksum" | "remove" | "link";

interface DialogState {
  kind: DialogKind | null;
  record: DownloadRecord | null;
  open: (kind: DialogKind, record: DownloadRecord) => void;
  close: () => void;
}

export const useDialogs = create<DialogState>((set) => ({
  kind: null,
  record: null,
  open: (kind, record) => set({ kind, record }),
  close: () => set({ kind: null }),
}));

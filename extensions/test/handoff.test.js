// The download handoff against a stand-in browser: the browser's copy may only go away once Velora has
// the download.
import { beforeEach, describe, expect, it, vi } from "vitest";

const event = () => {
  const listeners = [];
  return { addListener: (f) => listeners.push(f), hasListener: (f) => listeners.includes(f), fire: (...a) => Promise.all(listeners.map((f) => f(...a))) };
};

/** A browser with one download; `answer` plays Velora. */
async function browser({ answer, stored = {} }) {
  const store = { handoff: { enabled: true, extensions: ["zip"], minSizeMb: 1 }, ...stored };
  const log = [];
  const created = event();
  const op = (name) => vi.fn(async (x) => void log.push(`${name} ${x.id ?? x}`));
  const chrome = {
    contextMenus: { onClicked: event() },
    runtime: {
      id: "self",
      onInstalled: event(),
      onStartup: event(),
      connectNative: () => {
        const port = { onMessage: event(), onDisconnect: event(), disconnect: () => {} };
        port.postMessage = (m) => {
          log.push("ask");
          answer(m, (r) => port.onMessage.fire(r), () => port.onDisconnect.fire());
        };
        return port;
      },
    },
    storage: { local: { get: async (d) => ({ ...d, ...Object.fromEntries(Object.keys(d).filter((k) => k in store).map((k) => [k, store[k]])) }), set: async (v) => void Object.assign(store, v) } },
    downloads: { onCreated: created, pause: op("pause"), resume: op("resume"), cancel: op("cancel"), erase: op("erase") },
    permissions: { onAdded: event() },
    action: { setBadgeBackgroundColor: async () => {}, setBadgeText: async () => {} },
  };
  vi.stubGlobal("browser", undefined);
  vi.stubGlobal("chrome", chrome);
  vi.resetModules();
  await import("../chromium/background.js");
  return { log, store, start: (item) => created.fire({ id: 7, url: "https://e.com/a.zip", totalBytes: 9e6, ...item }) };
}

describe("download handoff", () => {
  beforeEach(() => vi.unstubAllGlobals());

  it("cancels the browser's copy only after Velora added it", async () => {
    const b = await browser({ answer: (_m, reply) => reply({ ok: true }) });
    await b.start();
    expect(b.log).toEqual(["pause 7", "ask", "cancel 7", "erase 7"]);
    expect(b.store.heldDownloads).toEqual([]);
  });

  it("continues in the browser when the user declines", async () => {
    const b = await browser({ answer: (_m, reply) => reply({ ok: false, error: "declined" }) });
    await b.start();
    expect(b.log).toEqual(["pause 7", "ask", "resume 7"]);
    expect(b.store.heldDownloads).toEqual([]);
  });

  it("continues in the browser when Velora closes without answering", async () => {
    const b = await browser({ answer: (_m, _reply, close) => close() });
    await b.start();
    expect(b.log).toEqual(["pause 7", "ask", "resume 7"]);
  });

  it("releases a download left paused by a stopped service worker", async () => {
    const b = await browser({ answer: () => {}, stored: { heldDownloads: [3] } });
    await vi.waitFor(() => expect(b.store.heldDownloads).toEqual([]));
    expect(b.log).toEqual(["resume 3"]);
  });

  it("passes on only a file name the browser settled on", async () => {
    const names = [];
    const b = await browser({ answer: (m, reply) => (names.push(m.filename), reply({ ok: true })) });
    await b.start({ filename: "" });
    await b.start({ id: 8, filename: "C:\\Users\\me\\Report 2026.zip" });
    expect(names).toEqual([undefined, "Report 2026.zip"]);
  });
});

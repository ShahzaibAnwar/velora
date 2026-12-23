import { api, askVelora, DEFAULT_HANDOFF, extensionOf, isHttp, sendToVelora, unsupportedVideoSite } from "./common.js";

const MENU_LINK = "velora-link";
const MENU_MEDIA = "velora-media";
const MENU_PAGE = "velora-page";

async function createMenus() {
  await api.contextMenus.removeAll();
  api.contextMenus.create({ id: MENU_LINK, title: "Download link with Velora", contexts: ["link"] });
  api.contextMenus.create({ id: MENU_MEDIA, title: "Download with Velora", contexts: ["image", "video", "audio"] });
  api.contextMenus.create({ id: MENU_PAGE, title: "Send page address to Velora", contexts: ["page"] });
}

api.runtime.onInstalled.addListener(createMenus);
api.runtime.onStartup?.addListener(createMenus);

async function flash(ok) {
  try {
    await api.action.setBadgeBackgroundColor({ color: ok ? "#34E6A3" : "#FF718B" });
    await api.action.setBadgeText({ text: ok ? "✓" : "!" });
    setTimeout(() => api.action.setBadgeText({ text: "" }), 2500);
  } catch {
    // Badges are cosmetic.
  }
}

api.contextMenus.onClicked.addListener(async (info, tab) => {
  let url = info.menuItemId === MENU_LINK ? info.linkUrl : info.menuItemId === MENU_MEDIA ? info.srcUrl : info.pageUrl;
  // Sites play videos as browser streams (blob:); send the page instead and Velora reads it (the
  // post's MP4 on X, yt-dlp elsewhere).
  if (info.menuItemId === MENU_MEDIA && !isHttp(url) && isHttp(info.pageUrl)) url = info.pageUrl;
  const magnet = /^magnet:\?/i.test(url ?? "");
  // DRM streaming services are not sent; Velora could only save the web page itself.
  if ((!isHttp(url) && !magnet) || unsupportedVideoSite(url)) {
    await flash(false);
    return;
  }
  const res = await sendToVelora({
    type: "add",
    url,
    referrer: isHttp(tab?.url) ? tab.url : undefined,
    pageTitle: tab?.title,
    source: "context-menu",
  });
  await flash(res.ok);
});

// --- Optional download handoff -------------------------------------------------------------------
// Off by default and only active once the user grants the optional "downloads" permission in the
// options page. The browser's copy is paused while Velora (or the user, in Velora's Add dialog)
// decides. It is cancelled only once Velora has the download; in every other case it resumes.

// Paused downloads are also noted in storage: browsers stop idle service workers, and a download must
// not stay paused because of that.
const HELD = "heldDownloads";
const inFlight = new Set();
let heldQueue = Promise.resolve();

function updateHeld(change) {
  heldQueue = heldQueue.then(async () => {
    const { [HELD]: ids = [] } = await api.storage.local.get({ [HELD]: [] });
    await api.storage.local.set({ [HELD]: change(ids) });
  }).catch(() => {});
  return heldQueue;
}

async function resumeInBrowser(id) {
  try {
    await api.downloads.resume(id);
  } catch {
    // Already finished, removed, or never paused.
  }
}

/** Resume downloads left paused by an earlier run of this worker. */
async function releaseStale() {
  if (!api.downloads) return;
  const { [HELD]: ids = [] } = await api.storage.local.get({ [HELD]: [] });
  const stale = ids.filter((id) => !inFlight.has(id));
  if (!stale.length) return;
  await Promise.all(stale.map(resumeInBrowser));
  await updateHeld((now) => now.filter((id) => !stale.includes(id)));
}

async function onDownloadCreated(item) {
  const { handoff } = await api.storage.local.get({ handoff: DEFAULT_HANDOFF });
  if (!handoff.enabled) return;
  const url = item.finalUrl || item.url;
  if (!isHttp(url) || item.byExtensionId === api.runtime.id) return;
  const name = (item.filename || "").split(/[\\/]/).pop();
  const ext = extensionOf(url) || extensionOf("https://x/" + name);
  if (!handoff.extensions.includes(ext)) return;
  if (item.totalBytes > 0 && item.totalBytes < handoff.minSizeMb * 1024 * 1024) return;

  inFlight.add(item.id);
  let accepted = false;
  try {
    await updateHeld((ids) => [...ids, item.id]);
    await api.downloads.pause(item.id).catch(() => {});
    const res = await askVelora({
      type: "add",
      url,
      referrer: isHttp(item.referrer) ? item.referrer : undefined,
      // Only a name the browser settled on. Velora gets the server's name itself.
      filename: name || undefined,
      source: "handoff",
    });
    accepted = res.ok;
    if (accepted) {
      try {
        await api.downloads.cancel(item.id);
        await api.downloads.erase({ id: item.id });
      } catch {
        // The browser may already have finished a tiny file.
      }
    }
  } finally {
    if (!accepted) await resumeInBrowser(item.id);
    inFlight.delete(item.id);
    await updateHeld((ids) => ids.filter((id) => id !== item.id));
  }
  await flash(accepted);
}

function registerHandoff() {
  if (api.downloads && !api.downloads.onCreated.hasListener(onDownloadCreated)) {
    api.downloads.onCreated.addListener(onDownloadCreated);
  }
}

registerHandoff();
api.permissions.onAdded.addListener(registerHandoff);
releaseStale();

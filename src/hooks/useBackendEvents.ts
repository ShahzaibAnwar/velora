import { useEffect } from "react";

import { api, listen, onFilesDropped, toError } from "@/lib/api";
import { useStore } from "@/lib/store";
import { toast } from "@/lib/toast";
import type { EngineEvent, Update, WhenDone } from "@/types/engine";

export interface ApprovalRequest {
  origin: string;
  browser: string;
}

/** Load initial state and subscribe to engine, clipboard and browser-bridge events. */
export function useBackendEvents(onApproval: (req: ApprovalRequest) => void) {
  useEffect(() => {
    const s = useStore.getState();
    let disposed = false;
    const unlisten: (() => void)[] = [];
    const sub = <T,>(event: string, handler: (p: T) => void) =>
      listen<T>(event, handler).then((u) => (disposed ? u() : unlisten.push(u)));

    sub<EngineEvent>("engine://event", (e) => useStore.getState().applyEvent(e));
    sub<{ url: string }>("clipboard://link", ({ url }) => {
      const name = decodeURIComponent(url.split("?")[0].split("/").pop() || url);
      toast.info("Download link copied", name, { label: "Download with Velora", run: () => useStore.getState().openAdd({ url }) });
    });
    // The event only says something is waiting; links sent before this window was ready are picked up
    // by the first call.
    const takeBrowserAdds = () =>
      api
        .takeBrowserAdds()
        .then((adds) => adds.forEach((a) => useStore.getState().openAdd({ url: a.url, referrer: a.referrer, fileName: a.filename, browserId: a.id })))
        .catch(() => {});
    sub<null>("bridge://add", takeBrowserAdds).then(takeBrowserAdds);
    sub<ApprovalRequest>("bridge://approval", onApproval);
    sub<WhenDone>("app://when-done", (whenDone) => useStore.setState({ whenDone }));
    api.getWhenDone().then((whenDone) => useStore.setState({ whenDone })).catch(() => {});
    sub<Update | null>("app://update", (update) => useStore.setState({ update }));
    api.getUpdate().then((update) => useStore.setState({ update })).catch(() => {});
    // A click on a notification.
    sub<string>("app://select", (id) => {
      const s = useStore.getState();
      if (!s.downloads[id]) return;
      s.setView("all");
      s.select(id);
    });
    sub<null>("app://add", () => useStore.getState().openAdd());
    sub<{ urls: string[] }>("app://urls", ({ urls }) => useStore.getState().openAdd(urls.length === 1 ? { url: urls[0] } : { urls }));

    onFilesDropped(async (paths) => {
      const torrents = paths.filter((p) => /\.torrent$/i.test(p));
      if (!torrents.length) return void toast.info("Drop .torrent files here", "Velora can't open other files this way.");
      const links: string[] = [];
      for (const path of torrents) {
        try {
          links.push(await api.importTorrent(path));
        } catch (e) {
          toast.error("Couldn't open the torrent", toError(e).message);
        }
      }
      if (links.length) useStore.getState().openAdd(links.length === 1 ? { url: links[0] } : { urls: links });
    }).then((u) => (disposed ? u() : unlisten.push(u)));

    Promise.all([api.listDownloads(), api.getSettings(), api.getStats()])
      .then(([list, settings, stats]) => {
        s.setAll(list);
        s.setSettings(settings);
        s.setStats(stats);
      })
      .catch((e) => toast.error("Couldn't load your downloads", toError(e).message));

    return () => {
      disposed = true;
      unlisten.forEach((u) => u());
    };
  }, [onApproval]);
}

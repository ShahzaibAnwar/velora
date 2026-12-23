import { useEffect, useState } from "react";
import { AlertTriangle, Sparkles } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Spinner } from "@/components/ui/feedback";
import { Dialog } from "@/components/ui/overlay";
import { attempt } from "@/lib/actions";
import { api, toError } from "@/lib/api";
import { formatBytes } from "@/lib/format";
import { useStore } from "@/lib/store";

/** Release notes without the Markdown signs. */
const plain = (md: string) =>
  md
    .replace(/^#+\s*/gm, "")
    .replace(/\*\*|__|`/g, "")
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/^\s*[-*]\s+/gm, "• ");

export function UpdateDialog() {
  const update = useStore((s) => s.update);
  const open = useStore((s) => s.updateOpen);
  const active = useStore((s) => Object.keys(s.progress).length);
  const resumes = useStore((s) => s.settings?.resumeOnStartup);
  const [busy, setBusy] = useState(false);
  const [percent, setPercent] = useState<number | null>(null);
  const [problem, setProblem] = useState("");
  const close = () => useStore.setState({ updateOpen: false });

  useEffect(() => {
    if (!busy) return;
    const t = window.setInterval(() => {
      api
        .updateProgress()
        .then((p) => setPercent(p?.total ? Math.floor((p.downloaded / p.total) * 100) : null))
        .catch(() => {});
    }, 400);
    return () => window.clearInterval(t);
  }, [busy]);

  if (!update) return null;

  const install = async () => {
    setBusy(true);
    setPercent(null);
    setProblem("");
    try {
      await api.installUpdate();
    } catch (e) {
      setProblem(toError(e).message);
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onOpenChange={(o) => !o && close()}
      title={`Velora ${update.version} is available`}
      description={`${formatBytes(update.size)} from GitHub, checked against its published SHA-256 before it runs.`}
      icon={<Sparkles size={20} className="mt-0.5 text-accent" />}
      width={520}
      footer={
        <>
          <Button variant="ghost" className="mr-auto" onClick={() => attempt("Couldn't open the link", () => api.openExternal(update.pageUrl))}>
            View on GitHub
          </Button>
          <Button variant="ghost" onClick={close}>
            {busy ? "Hide" : "Later"}
          </Button>
          <Button variant="primary" onClick={install} disabled={busy}>
            {busy && <Spinner size={14} className="text-on-accent" />}
            {busy ? (percent == null || percent >= 100 ? "Preparing" : `Downloading ${percent}%`) : "Update and restart"}
          </Button>
        </>
      }
    >
      <div className="grid gap-3">
        {update.notes && (
          <p className="scroll-area max-h-60 rounded-xl border border-line bg-hover p-3 text-[12.5px] leading-relaxed whitespace-pre-line text-muted" data-selectable>
            {plain(update.notes)}
          </p>
        )}
        {active > 0 && (
          <p className="text-[12px] text-muted">
            {resumes ? "Running downloads stop for the update and continue after the restart." : "Running downloads stop for the update. Their progress is kept; resume them afterwards."}
          </p>
        )}
        {problem && (
          <p className="flex items-start gap-1.5 text-[12px] text-amber" role="alert">
            <AlertTriangle size={13} className="mt-0.5 shrink-0" />
            <span>{problem}</span>
          </p>
        )}
      </div>
    </Dialog>
  );
}

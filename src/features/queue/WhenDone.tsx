import { useRef } from "react";
import { MoonStar, Power } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Select } from "@/components/ui/inputs";
import { Dialog } from "@/components/ui/overlay";
import { attempt } from "@/lib/actions";
import { api } from "@/lib/api";
import { useStore } from "@/lib/store";
import type { WhenDone } from "@/types/engine";

type Action = WhenDone["action"];

const LABELS: Record<Action, string> = { nothing: "Do nothing", quit: "Quit Velora", sleep: "Sleep", shutDown: "Shut down" };

export async function setWhenDone(action: Action) {
  const whenDone = await attempt("Couldn't change this", () => api.setWhenDone(action));
  if (whenDone) useStore.setState({ whenDone });
}

/** What happens once all downloads are finished. Applies once. */
export function WhenDoneSelect() {
  const action = useStore((s) => s.whenDone.action);
  return (
    <div className="flex items-center gap-2 text-[12px] text-muted">
      When finished
      <Select ariaLabel="When downloads finish" value={action} onValueChange={setWhenDone} className="h-8 w-32" options={(Object.keys(LABELS) as Action[]).map((value) => ({ value, label: LABELS[value] }))} />
    </div>
  );
}

export const whenDoneHint: Record<Action, string | null> = { nothing: null, quit: "Then quit", sleep: "Then sleep", shutDown: "Then shut down" };

const COUNTDOWN: Record<Action, string> = { nothing: "", quit: "Velora quits", sleep: "Going to sleep", shutDown: "Shutting down" };

/** The last chance to stop it. Shown for a minute. */
export function WhenDoneCountdown() {
  const current = useStore((s) => s.whenDone);
  // Keep the text while the dialog fades out.
  const shown = useRef(current);
  if (current.secondsLeft != null) shown.current = current;
  const { action, secondsLeft } = shown.current;
  const stop = () => setWhenDone("nothing");
  const Icon = action === "sleep" ? MoonStar : Power;
  return (
    <Dialog
      open={current.secondsLeft != null}
      onOpenChange={(o) => !o && stop()}
      title={`${COUNTDOWN[action]} in ${secondsLeft ?? 0} second${secondsLeft === 1 ? "" : "s"}`}
      description="Your downloads are finished."
      icon={<Icon size={20} className="mt-0.5 text-accent" />}
      width={420}
      footer={
        <Button variant="primary" onClick={stop}>
          Cancel
        </Button>
      }
    >
      <p className="text-[12.5px] text-muted">{action === "shutDown" ? "Programs with unsaved work can still stop the shutdown." : "Choose Cancel to keep working."}</p>
    </Dialog>
  );
}

import { Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/overlay";
import { clearRecords, useClearDialog, withPartialData } from "@/lib/actions";
import { formatBytes } from "@/lib/format";

/** Asks before clearing entries, and says exactly what happens to the data on disk. */
export function ClearDialog() {
  const { records, close } = useClearDialog();
  const partial = withPartialData(records ?? []);
  const bytes = partial.reduce((n, r) => n + r.downloaded, 0);
  const count = records?.length ?? 0;
  const run = (list: typeof records) => {
    close();
    if (list?.length) clearRecords(list);
  };
  return (
    <Dialog
      open={records !== null}
      onOpenChange={(o) => !o && close()}
      title={`Clear ${count} item${count === 1 ? "" : "s"} from the list?`}
      description={
        partial.length
          ? `Finished files stay on your disk. ${partial.length === 1 ? "One unfinished download" : `${partial.length} unfinished downloads`} would lose ${formatBytes(bytes)} that ${partial.length === 1 ? "it" : "they"} could still continue from.`
          : "Files on your disk stay where they are."
      }
      icon={<Trash2 size={20} className="mt-0.5 text-coral" />}
      width={480}
      footer={
        <>
          <Button variant="ghost" onClick={close}>Cancel</Button>
          {partial.length > 0 && partial.length < count && (
            <Button variant="secondary" onClick={() => run(records!.filter((r) => !partial.includes(r)))}>Keep unfinished</Button>
          )}
          <Button variant="danger" onClick={() => run(records)}>{partial.length ? "Clear and delete" : "Clear"}</Button>
        </>
      }
    >
      <span />
    </Dialog>
  );
}

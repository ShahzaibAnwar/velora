import { Trash2 } from "lucide-react";

import { Button } from "@/components/ui/button";
import { Dialog } from "@/components/ui/overlay";
import { bulk, clearRecords, useClearDialog, withPartialData } from "@/lib/actions";
import { formatBytes } from "@/lib/format";

/** Asks before clearing entries, and says exactly what happens to the data on disk. */
export function ClearDialog() {
  const { records, files, close } = useClearDialog();
  const partial = withPartialData(records ?? []);
  const bytes = partial.reduce((n, r) => n + r.downloaded, 0);
  const count = records?.length ?? 0;
  const run = (list: typeof records) => {
    close();
    if (list?.length) (files ? bulk.deleteFiles : clearRecords)(list);
  };
  const finished = (records ?? []).filter((r) => r.status === "completed").length;
  const lost = partial.length
    ? `${partial.length === 1 ? "One unfinished download" : `${partial.length} unfinished downloads`} would lose ${formatBytes(bytes)} that ${partial.length === 1 ? "it" : "they"} could still continue from.`
    : "";
  return (
    <Dialog
      open={records !== null}
      onOpenChange={(o) => !o && close()}
      title={files ? `Delete ${count} download${count === 1 ? "" : "s"}?` : `Clear ${count} item${count === 1 ? "" : "s"} from the list?`}
      description={
        files
          ? `${finished ? `${finished} finished file${finished === 1 ? "" : "s"} will be moved to the Recycle Bin. ` : ""}${lost}`.trim() || "They will be removed from the list."
          : lost
            ? `Finished files stay on your disk. ${lost}`
            : "Files on your disk stay where they are."
      }
      icon={<Trash2 size={20} className="mt-0.5 text-coral" />}
      width={480}
      footer={
        <>
          <Button variant="ghost" onClick={close}>Cancel</Button>
          {!files && partial.length > 0 && partial.length < count && (
            <Button variant="secondary" onClick={() => run(records!.filter((r) => !partial.includes(r)))}>Keep unfinished</Button>
          )}
          <Button variant="danger" onClick={() => run(records)}>{files ? "Delete" : partial.length ? "Clear and delete" : "Clear"}</Button>
        </>
      }
    >
      <span />
    </Dialog>
  );
}

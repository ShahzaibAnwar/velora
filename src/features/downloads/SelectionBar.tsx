import { AnimatePresence, motion } from "motion/react";
import { CircleSlash, FolderInput, Pause, Play, Trash2, X } from "lucide-react";

import { Button, IconButton } from "@/components/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@/components/ui/overlay";
import { bulk, canPause, canStart, useClearDialog } from "@/lib/actions";
import { CATEGORIES, categoryMeta } from "@/lib/fileTypes";
import { useStore } from "@/lib/store";
import { isRunning, type DownloadRecord } from "@/types/engine";

/** What can be done with the selected downloads; only actions that apply to at least one are shown. */
export function SelectionBar() {
  const selection = useStore((s) => s.selection);
  const downloads = useStore((s) => s.downloads);
  const visible = useStore((s) => s.visibleIds);
  const setSelection = useStore((s) => s.setSelection);
  const records = [...selection].map((id) => downloads[id]).filter((r): r is DownloadRecord => Boolean(r));
  const ask = useClearDialog((s) => s.ask);
  const retry = records.some((r) => r.status === "failed" || r.status === "cancelled");

  return (
    <AnimatePresence>
      {records.length > 0 && (
        <motion.div
          initial={{ opacity: 0, y: 16 }}
          animate={{ opacity: 1, y: 0 }}
          exit={{ opacity: 0, y: 16 }}
          transition={{ type: "spring", stiffness: 460, damping: 34 }}
          className="pointer-events-none absolute inset-x-0 bottom-4 z-20 flex justify-center px-7"
        >
          <div role="toolbar" aria-label="Selected downloads" className="pointer-events-auto flex flex-wrap items-center gap-1.5 rounded-2xl border border-line-strong bg-raised py-2 pr-2 pl-4 shadow-lg">
            <span className="mr-1 text-[12.5px] font-semibold tabular" aria-live="polite">
              {records.length} selected
            </span>
            {records.length < visible.length && (
              <Button size="sm" variant="ghost" onClick={() => setSelection(visible)}>
                Select all {visible.length}
              </Button>
            )}
            <div className="mx-1 h-5 w-px bg-line" />
            {records.some(canPause) && (
              <Button size="sm" variant="ghost" icon={<Pause size={14} />} onClick={() => bulk.pause(records)}>
                Pause
              </Button>
            )}
            {records.some(canStart) && (
              <Button size="sm" variant="ghost" icon={<Play size={14} />} onClick={() => bulk.start(records)}>
                {retry ? "Retry" : "Resume"}
              </Button>
            )}
            {records.some((r) => !isRunning(r.status)) && (
              <Menu>
                <MenuTrigger asChild>
                  <Button size="sm" variant="ghost" icon={<FolderInput size={14} />}>
                    Move
                  </Button>
                </MenuTrigger>
                <MenuContent align="center">
                  {CATEGORIES.map((c) => {
                    const Icon = categoryMeta[c].icon;
                    return (
                      <MenuItem key={c} icon={<Icon size={15} />} onSelect={() => bulk.move(records, c)}>
                        {categoryMeta[c].label}
                      </MenuItem>
                    );
                  })}
                </MenuContent>
              </Menu>
            )}
            <Button size="sm" variant="ghost" icon={<CircleSlash size={14} />} onClick={() => ask(records)}>
              Remove
            </Button>
            <Button size="sm" variant="ghost" icon={<Trash2 size={14} />} className="text-coral" onClick={() => ask(records, true)}>
              Delete files
            </Button>
            <IconButton label="Clear selection (Esc)" onClick={() => setSelection([])}>
              <X size={16} />
            </IconButton>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}

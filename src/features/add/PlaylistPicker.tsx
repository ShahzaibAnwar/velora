import { useMemo, useState } from "react";
import { Check } from "lucide-react";

import { Input } from "@/components/ui/inputs";
import { cn } from "@/lib/cn";
import { formatDuration } from "@/lib/media";
import type { PlaylistEntry } from "@/types/engine";

/** A checklist of a playlist's videos. `have` marks the ones already in the download list. */
export function PlaylistPicker({
  entries,
  have,
  picked,
  onChange,
}: {
  entries: PlaylistEntry[];
  have: ReadonlySet<string>;
  picked: ReadonlySet<string>;
  onChange: (picked: Set<string>) => void;
}) {
  const [filter, setFilter] = useState("");
  const [last, setLast] = useState<number | null>(null);
  const shown = useMemo(() => entries.filter((e) => e.title.toLowerCase().includes(filter.trim().toLowerCase())), [entries, filter]);
  const all = shown.length > 0 && shown.every((e) => picked.has(e.url));

  const toggle = (index: number, range: boolean) => {
    const next = new Set(picked);
    const on = !picked.has(shown[index].url);
    const from = range && last != null ? last : index;
    for (const e of shown.slice(Math.min(from, index), Math.max(from, index) + 1)) {
      if (on) next.add(e.url);
      else next.delete(e.url);
    }
    setLast(index);
    onChange(next);
  };
  const toggleAll = () => {
    const next = new Set(picked);
    shown.forEach((e) => (all ? next.delete(e.url) : next.add(e.url)));
    onChange(next);
  };

  return (
    <div className="grid gap-2">
      <div className="flex items-center gap-3">
        <button type="button" onClick={toggleAll} className="text-[12px] font-semibold text-accent hover:underline">
          {all ? "Select none" : filter ? "Select these" : "Select all"}
        </button>
        <span className="text-[12px] text-muted tabular">
          {picked.size} of {entries.length} selected
        </span>
        {entries.length > 12 && <Input value={filter} onChange={(e) => { setFilter(e.target.value); setLast(null); }} placeholder="Filter by title" aria-label="Filter videos" className="ml-auto h-8 w-48" />}
      </div>
      <ul className="scroll-area grid max-h-60 gap-1" role="listbox" aria-multiselectable aria-label="Videos">
        {shown.map((e, i) => {
          const on = picked.has(e.url);
          return (
            <li key={e.url} role="option" aria-selected={on}>
              <button
                type="button"
                onClick={(ev) => toggle(i, ev.shiftKey)}
                className={cn("flex w-full items-center gap-2.5 rounded-xl border px-2.5 py-2 text-left transition", on ? "border-[color-mix(in_oklab,var(--accent)_40%,transparent)] bg-[color-mix(in_oklab,var(--accent)_7%,transparent)]" : "border-line bg-card hover:bg-hover")}
              >
                <span className={cn("grid size-4.5 shrink-0 place-items-center rounded-[6px] border", on ? "border-transparent bg-[var(--accent)] text-on-accent" : "border-line-strong")}>{on && <Check size={12} strokeWidth={3} />}</span>
                <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium" title={e.title}>
                  {e.title}
                </span>
                {have.has(e.url) && <span className="shrink-0 text-[11px] font-semibold text-mint">In your list</span>}
                <span className="shrink-0 text-[11.5px] text-subtle tabular">{formatDuration(e.durationSecs)}</span>
              </button>
            </li>
          );
        })}
        {shown.length === 0 && <li className="py-4 text-center text-[12.5px] text-muted">No title contains “{filter}”.</li>}
      </ul>
    </div>
  );
}

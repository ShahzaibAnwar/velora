import { useMemo, useState } from "react";
import { Check } from "lucide-react";

import { Input } from "@/components/ui/inputs";
import { cn } from "@/lib/cn";

export interface ChecklistItem {
  id: string;
  title: string;
  /** Shown on the right: a duration or a size. */
  detail?: string;
  note?: string;
}

/** A long checklist with range selection and a filter: a playlist's videos or a torrent's files. */
export function Checklist({
  items,
  label,
  picked,
  onChange,
}: {
  items: ChecklistItem[];
  label: string;
  picked: ReadonlySet<string>;
  onChange: (picked: Set<string>) => void;
}) {
  const [filter, setFilter] = useState("");
  const [last, setLast] = useState<number | null>(null);
  const shown = useMemo(() => items.filter((e) => e.title.toLowerCase().includes(filter.trim().toLowerCase())), [items, filter]);
  const all = shown.length > 0 && shown.every((e) => picked.has(e.id));

  const toggle = (index: number, range: boolean) => {
    const next = new Set(picked);
    const on = !picked.has(shown[index].id);
    const from = range && last != null ? last : index;
    for (const e of shown.slice(Math.min(from, index), Math.max(from, index) + 1)) {
      if (on) next.add(e.id);
      else next.delete(e.id);
    }
    setLast(index);
    onChange(next);
  };
  const toggleAll = () => {
    const next = new Set(picked);
    shown.forEach((e) => (all ? next.delete(e.id) : next.add(e.id)));
    onChange(next);
  };

  return (
    <div className="grid gap-2">
      <div className="flex items-center gap-3">
        <button type="button" onClick={toggleAll} className="text-[12px] font-semibold text-accent hover:underline">
          {all ? "Select none" : filter ? "Select these" : "Select all"}
        </button>
        <span className="text-[12px] text-muted tabular">
          {picked.size} of {items.length} selected
        </span>
        {items.length > 12 && <Input value={filter} onChange={(e) => { setFilter(e.target.value); setLast(null); }} placeholder="Filter" aria-label={`Filter ${label.toLowerCase()}`} className="ml-auto h-8 w-48" />}
      </div>
      <ul className="scroll-area grid max-h-60 gap-1" role="listbox" aria-multiselectable aria-label={label}>
        {shown.map((e, i) => {
          const on = picked.has(e.id);
          return (
            <li key={e.id} role="option" aria-selected={on}>
              <button
                type="button"
                onClick={(ev) => toggle(i, ev.shiftKey)}
                className={cn("flex w-full items-center gap-2.5 rounded-xl border px-2.5 py-2 text-left transition", on ? "border-[color-mix(in_oklab,var(--accent)_40%,transparent)] bg-[color-mix(in_oklab,var(--accent)_7%,transparent)]" : "border-line bg-card hover:bg-hover")}
              >
                <span className={cn("grid size-4.5 shrink-0 place-items-center rounded-[6px] border", on ? "border-transparent bg-[var(--accent)] text-on-accent" : "border-line-strong")}>{on && <Check size={12} strokeWidth={3} />}</span>
                <span className="min-w-0 flex-1 truncate text-[12.5px] font-medium" title={e.title}>
                  {e.title}
                </span>
                {e.note && <span className="shrink-0 text-[11px] font-semibold text-mint">{e.note}</span>}
                <span className="shrink-0 text-[11.5px] text-subtle tabular">{e.detail}</span>
              </button>
            </li>
          );
        })}
        {shown.length === 0 && <li className="py-4 text-center text-[12.5px] text-muted">Nothing contains “{filter}”.</li>}
      </ul>
    </div>
  );
}

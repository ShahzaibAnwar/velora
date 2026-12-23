import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ClearDialog } from "@/features/downloads/ClearDialog";
import { useClearDialog } from "@/lib/actions";
import { api } from "@/lib/api";
import type { DownloadRecord } from "@/types/engine";

const rec = (id: string, partial: Partial<DownloadRecord>) => ({ id, status: "failed", downloaded: 0, keepFiles: false, ...partial }) as DownloadRecord;

describe("ClearDialog", () => {
  const remove = vi.spyOn(api, "remove").mockResolvedValue(undefined);
  beforeEach(() => remove.mockClear());

  it("names the data that would be lost and can keep it", () => {
    render(<ClearDialog />);
    act(() => useClearDialog.getState().ask([rec("a", { downloaded: 2 * 1024 ** 3 }), rec("b", {}), rec("c", { status: "completed", downloaded: 500 })]));
    expect(screen.getByText(/One unfinished download would lose 2\.0 GB/)).toBeInTheDocument();
    fireEvent.click(screen.getByText("Keep unfinished"));
    expect(remove).toHaveBeenCalledWith(["b", "c"]);
  });

  it("doesn't count a finished torrent that was started again as partial", () => {
    render(<ClearDialog />);
    act(() => useClearDialog.getState().ask([rec("t", { status: "cancelled", downloaded: 900, keepFiles: true })]));
    expect(screen.getByText("Files on your disk stay where they are.")).toBeInTheDocument();
    expect(screen.queryByText("Keep unfinished")).toBeNull();
  });
});

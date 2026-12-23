import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";

import { useHotkeys } from "@/hooks/useHotkeys";
import { api } from "@/lib/api";
import { useStore } from "@/lib/store";
import type { DownloadRecord } from "@/types/engine";

const rec = (id: string, status: DownloadRecord["status"]) => ({ id, status, fileName: `${id}.zip`, downloaded: 0 }) as DownloadRecord;

function Page() {
  useHotkeys();
  return <button>Pause all</button>;
}

beforeEach(() => {
  vi.restoreAllMocks();
  useStore.setState({ downloads: { done: rec("done", "completed"), a: rec("a", "failed"), b: rec("b", "paused") }, selectedId: "done", selection: new Set(), addOpen: false });
});

it("Enter on a button doesn't also open the selected file", () => {
  const open = vi.spyOn(api, "openFile").mockResolvedValue(undefined);
  render(<Page />);
  fireEvent.keyDown(screen.getByText("Pause all"), { key: "Enter" });
  expect(open).not.toHaveBeenCalled();
  fireEvent.keyDown(document.body, { key: "Enter" });
  expect(open).toHaveBeenCalledWith("done");
});

it("Space starts every selected download through the queue", () => {
  const enqueue = vi.spyOn(api, "enqueue").mockResolvedValue(2);
  useStore.setState({ selection: new Set(["done", "a", "b"]) });
  render(<Page />);
  fireEvent.keyDown(document.body, { key: " " });
  expect(enqueue).toHaveBeenCalledWith(["a", "b"]);
});

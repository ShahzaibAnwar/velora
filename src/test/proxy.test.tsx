import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";

import { TooltipProvider } from "@/components/ui/overlay";
import { SettingsPage } from "@/features/settings/SettingsPage";
import { api } from "@/lib/api";
import { useStore } from "@/lib/store";

it("a manual proxy can be set up from scratch", async () => {
  const settings = await api.getSettings();
  useStore.setState({ settings: { ...settings, proxy: { mode: "system", url: "" } } });
  // The engine refuses manual mode without an address, like the real one.
  const update = vi.spyOn(api, "updateSettings").mockImplementation(async (s) => {
    if (s.proxy.mode === "manual" && !s.proxy.url) throw { code: "proxy", message: "no address" };
    return s;
  });
  render(
    <TooltipProvider>
      <SettingsPage />
    </TooltipProvider>,
  );
  fireEvent.click(screen.getByText("Network"));
  fireEvent.click(await screen.findByText("Manual"));
  const field = await screen.findByPlaceholderText("http://proxy.example.com:8080");
  expect(update).not.toHaveBeenCalled();
  fireEvent.change(field, { target: { value: " http://10.0.0.1:3128 " } });
  fireEvent.blur(field);
  await waitFor(() => expect(useStore.getState().settings?.proxy).toEqual({ mode: "manual", url: "http://10.0.0.1:3128" }));
  expect(screen.getByPlaceholderText("http://proxy.example.com:8080")).toHaveValue("http://10.0.0.1:3128");
});

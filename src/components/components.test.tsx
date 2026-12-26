import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, test, vi } from "vitest";
import { attempt, useApp } from "@/store";
import { backend } from "@/test/backend";
import { device, monitor, net, settings } from "@/test/fixtures";
import { DeviceWorkspace } from "./DeviceWorkspace";
import { Onboarding } from "./Onboarding";
import { Shell } from "./Shell";
import { NumberInput, TipProvider } from "./ui";
import Devices from "@/pages/Devices";
import Diagnostics from "@/pages/Diagnostics";

type Args = Record<string, unknown>;
const sent = (cmd: string) => backend.calls.filter((c) => c[0] === cmd).map((c) => c[1] as Args);
beforeEach(() => {
  backend.calls.length = 0;
  backend.replies = { range_check: { cidr: "10.0.0.0/24", hosts: 254 }, events_list: [], device_reach: [], connectivity_history: [], topology_get: { positions: [], links: [] } };
  useApp.setState({ ready: true, settings, net, devices: [], monitors: [], info: { version: "1", os: "macos", icmpError: null, macHidden: true, macNote: null } });
});
const show = (el: React.ReactNode) => render(<TipProvider>{el}</TipProvider>);

test("scanning cannot start before the person confirms permission", async () => {
  show(<Onboarding />);
  const start = screen.getByRole("button", { name: "Start scanning" });
  expect(start).toHaveProperty("disabled", true);
  await waitFor(() => expect(screen.getByRole("checkbox")).toHaveProperty("disabled", false));
  await userEvent.click(screen.getByRole("checkbox"));
  await waitFor(() => expect(start).toHaveProperty("disabled", false));
  // Changing the range withdraws the confirmation.
  await userEvent.type(screen.getByRole("textbox"), "8");
  expect(start).toHaveProperty("disabled", true);
  expect(sent("onboard")).toEqual([]);
});

test("setup without scanning authorizes nothing", async () => {
  show(<Onboarding />);
  await userEvent.click(screen.getByRole("button", { name: "Set up without scanning" }));
  expect(sent("onboard")).toEqual([{ cidr: null, confirmed: false, autoDiscovery: false, internetCheck: false }]);
  expect(sent("discovery_start")).toEqual([]);
});

test("the inventory separates hidden, unknown and inferred facts", () => {
  useApp.setState({ devices: [device("kitchen", { category: "tv", categoryCertainty: "inferred" }, "10.0.0.9"), device("typed in", { manual: true, lastSeen: null, sources: [] })] });
  show(<Devices />);
  const seen = screen.getByRole("row", { name: /kitchen/ });
  expect(within(seen).getByText("Hidden by macOS")).toBeTruthy();
  expect(seen.textContent).toContain("(inferred)");
  expect(within(screen.getByRole("row", { name: /typed in/ })).queryByText("Hidden by macOS")).toBeNull();
});

test("editing a name does not claim that the person confirmed the type", async () => {
  const { DeviceActions } = await import("./DeviceWorkspace");
  show(<DeviceActions device={device("tv", { category: "tv", categoryCertainty: "inferred" })} />);
  await userEvent.click(screen.getByRole("button", { name: "Edit" }));
  const name = screen.getByRole("textbox", { name: /^Name/ });
  await userEvent.clear(name);
  await userEvent.type(name, "Living room");
  await userEvent.click(screen.getByRole("button", { name: "Save device" }));
  const [args] = sent("device_update");
  expect(args?.patch).toMatchObject({ name: "Living room" });
  expect(args?.patch).not.toHaveProperty("category");
});

test("an unrecognized device offers recognition", async () => {
  show(<DeviceWorkspace device={device("x", { recognized: false })} />);
  await userEvent.click(screen.getByRole("button", { name: "I recognize it" }));
  expect(sent("device_update")[0]).toEqual({ id: "x", patch: { recognized: true } });
});

test("port checks need a confirmation that names the host", async () => {
  useApp.setState({ settings: { ...settings, portRate: 50, diagTimeoutMs: 1000, traceMaxHops: 30, pingCount: 3, pingIntervalMs: 1000 }, diag: { tool: "ports", host: "10.0.0.5" } });
  show(<Diagnostics />);
  await userEvent.click(screen.getByRole("button", { name: "Check ports" }));
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getByText("10.0.0.5")).toBeTruthy();
  const go = within(dialog).getByRole("button", { name: "Check ports" });
  expect(go).toHaveProperty("disabled", true);
  await userEvent.click(within(dialog).getByRole("checkbox"));
  await userEvent.click(go);
  expect(sent("diag_ports")[0]?.args).toMatchObject({ host: "10.0.0.5", authorizedHost: "10.0.0.5" });
});

test("results that arrive after a job has ended are still shown", async () => {
  useApp.setState({ settings: { ...settings, diagTimeoutMs: 1000, traceMaxHops: 30, pingCount: 3, pingIntervalMs: 1000 }, diag: { tool: "trace", host: "10.0.0.1" } });
  backend.replies.diag_trace = { ip: "10.0.0.1", reached: true };
  show(<Diagnostics />);
  await userEvent.click(screen.getByRole("button", { name: "Trace route" }));
  const { job } = sent("diag_trace")[0]?.args as { job: string };
  backend.handlers.diag?.({ payload: { job, type: "hop", hop: { ttl: 1, addrs: ["10.0.0.1"], rtts: [1, null, 2], reached: true, note: null } } });
  expect(await screen.findByText("10.0.0.1")).toBeTruthy();
  expect(screen.getByText(/lost/)).toBeTruthy();
});

test("the sidebar reports monitors that are down", () => {
  useApp.setState({ monitors: [monitor({ status: "down" }), monitor({ id: "off", status: "down", enabled: false })] });
  show(<Shell>content</Shell>);
  expect(screen.getByRole("button", { name: "Monitoring, 1 monitors down" })).toBeTruthy();
});

test("number fields clamp and never commit nonsense", async () => {
  const commit = vi.fn();
  render(<NumberInput aria-label="n" value={5} min={1} max={10} onCommit={commit} />);
  const input = screen.getByLabelText("n");
  await userEvent.clear(input);
  await userEvent.tab();
  expect(commit).not.toHaveBeenCalled();
  expect(input).toHaveProperty("value", "5");
  await userEvent.clear(input);
  await userEvent.type(input, "99{Enter}");
  expect(commit).toHaveBeenCalledWith(10);
});

test("a closed file dialog is not an error", async () => {
  expect(await attempt(() => Promise.reject({ kind: "cancelled", message: "Cancelled" }))).toBe(false);
  expect(useApp.getState().toasts).toEqual([]);
  await attempt(() => Promise.reject({ kind: "io", message: "Disk full" }));
  expect(useApp.getState().toasts[0]?.text).toBe("Disk full");
});

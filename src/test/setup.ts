import { cleanup } from "@testing-library/react";
import { afterEach, vi } from "vitest";
import { useApp } from "@/store";

vi.mock("@tauri-apps/api/core", async () => (await import("./backend")).core);
vi.mock("@tauri-apps/api/event", async () => (await import("./backend")).event);

const initial = useApp.getState();
afterEach(() => {
  cleanup();
  useApp.setState(initial, true);
  localStorage.clear();
});

// Browser features that jsdom lacks and Radix needs.
Element.prototype.hasPointerCapture = () => false;
Element.prototype.scrollIntoView = () => undefined;
vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });

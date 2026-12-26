import { getCurrentWindow } from "@tauri-apps/api/window";
import { Component, lazy, Suspense, useEffect, type ComponentType, type ReactNode } from "react";
import { ErrorNote, Loading } from "./components/common";
import { Onboarding } from "./components/Onboarding";
import { Shell } from "./components/Shell";
import { TipProvider } from "./components/ui";
import { useApp, type Page } from "./store";

const PAGES: Record<Page, ComponentType> = {
  dashboard: lazy(() => import("./pages/Dashboard")),
  map: lazy(() => import("./pages/NetworkMap")),
  devices: lazy(() => import("./pages/Devices")),
  bandwidth: lazy(() => import("./pages/Bandwidth")),
  monitoring: lazy(() => import("./pages/Monitoring")),
  diagnostics: lazy(() => import("./pages/Diagnostics")),
  events: lazy(() => import("./pages/Events")),
  integrations: lazy(() => import("./pages/Integrations")),
  reports: lazy(() => import("./pages/Reports")),
  settings: lazy(() => import("./pages/Settings")),
};

/** A failure on one page must not take down the others. */
class Boundary extends Component<{ children: ReactNode }, { error: Error | null }> {
  override state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  override render() {
    return this.state.error ? (
      <div className="p-4">
        <ErrorNote error={`This page failed to display: ${this.state.error.message}`} retry={() => this.setState({ error: null })} />
      </div>
    ) : (
      this.props.children
    );
  }
}

function useTheme() {
  const theme = useApp((s) => s.settings?.theme ?? "dark");
  useEffect(() => {
    const system = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => document.documentElement.classList.toggle("dark", theme === "dark" || (theme === "system" && system.matches));
    apply();
    // Keeps the title bar in step. Purely cosmetic, so a platform that refuses is fine.
    void getCurrentWindow()
      .setTheme(theme === "system" ? null : theme)
      .catch(() => undefined);
    system.addEventListener("change", apply);
    return () => system.removeEventListener("change", apply);
  }, [theme]);
}

export function App() {
  useTheme();
  const { ready, fatal, page, settings } = useApp();
  if (fatal)
    return (
      <div className="flex h-full items-center justify-center p-8">
        <ErrorNote error={`BakuNet could not start: ${fatal}`} retry={() => window.location.reload()} />
      </div>
    );
  if (!ready || !settings) return <Loading label="Starting BakuNet" />;
  if (!settings.onboarded)
    return (
      <TipProvider>
        <Onboarding />
      </TipProvider>
    );
  const Current = PAGES[page];
  return (
    <TipProvider>
      <Shell>
        <Boundary key={page}>
          <Suspense fallback={<Loading />}>
            <Current />
          </Suspense>
        </Boundary>
      </Shell>
    </TipProvider>
  );
}

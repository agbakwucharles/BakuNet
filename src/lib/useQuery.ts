import { useCallback, useEffect, useState } from "react";
import { call, on, toAppError } from "./api";
import type { AppError } from "./types";

interface Options {
  /** Refetch when any of these backend events arrive. */
  events?: string[];
  /** Refetch on a timer, in milliseconds. */
  every?: number;
  enabled?: boolean;
}

/** Load data from a command and keep it fresh. Earlier data stays visible while refetching. */
export function useQuery<T>(cmd: string, args: Record<string, unknown> = {}, { events = [], every, enabled = true }: Options = {}) {
  const key = JSON.stringify(args);
  const id = cmd + key;
  const [state, setState] = useState<{ id: string; data?: T; error?: AppError }>({ id: "" });
  const [tick, setTick] = useState(0);
  const reload = useCallback(() => setTick((t) => t + 1), []);
  const names = events.join();

  useEffect(() => {
    if (!enabled) return;
    let live = true;
    call<T>(cmd, JSON.parse(key) as Record<string, unknown>).then(
      (data) => live && setState({ id, data }),
      (e: unknown) => live && setState((s) => ({ id, error: toAppError(e), data: s.id === id ? s.data : undefined })),
    );
    return () => {
      live = false;
    };
  }, [cmd, key, id, tick, enabled]);

  useEffect(() => {
    let timer: number | undefined;
    // Events arrive in bursts. One refetch per burst is enough.
    const soon = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(reload, 150);
    };
    const offs = names ? names.split(",").map((e) => on(e, soon)) : [];
    const interval = every ? window.setInterval(reload, every) : undefined;
    return () => {
      offs.forEach((off) => off());
      window.clearTimeout(timer);
      window.clearInterval(interval);
    };
  }, [names, every, reload]);

  const current = state.id === id;
  return { data: current ? state.data : undefined, error: current ? state.error : undefined, loading: enabled && !current, reload };
}

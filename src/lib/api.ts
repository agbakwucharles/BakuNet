import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AppError } from "./types";

export function toAppError(e: unknown): AppError {
  if (e && typeof e === "object" && "message" in e && "kind" in e) return e as AppError;
  return { kind: "internal", message: typeof e === "string" ? e : "Something went wrong" };
}

/** Call a backend command. Always rejects with an AppError. */
export async function call<T = null>(cmd: string, args?: Record<string, unknown> | Uint8Array): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toAppError(e);
  }
}

type Handler = (payload: never) => void;
const hub = new Map<string, Set<Handler>>();

/** Subscribe to a backend event. One native listener serves every subscriber of the same event. */
export function on<T>(event: string, handler: (payload: T) => void): () => void {
  let set = hub.get(event);
  if (!set) {
    const created = new Set<Handler>();
    hub.set(event, created);
    void listen(event, (e) => created.forEach((h) => h(e.payload as never)));
    set = created;
  }
  set.add(handler as Handler);
  return () => void set.delete(handler as Handler);
}

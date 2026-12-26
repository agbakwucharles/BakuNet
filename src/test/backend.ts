type Handler = (e: { payload: unknown }) => void;

/** Stands in for the Rust side in component tests. `replies` holds values or functions of the arguments. */
export const backend = {
  calls: [] as [string, unknown][],
  replies: {} as Record<string, unknown>,
  handlers: {} as Record<string, Handler>,
};
export const core = {
  invoke: async (cmd: string, args: unknown) => {
    backend.calls.push([cmd, args]);
    const r = backend.replies[cmd];
    return typeof r === "function" ? (r as (a: unknown) => unknown)(args) : (r ?? null);
  },
};
export const event = {
  listen: async (name: string, h: Handler) => {
    backend.handlers[name] = h;
    return () => undefined;
  },
};

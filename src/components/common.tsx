import { CircleAlert, CircleCheck, CircleHelp, CircleSlash, Clock, EyeOff, LoaderCircle, TriangleAlert, type LucideIcon } from "lucide-react";
import { useEffect, useState, type ReactNode } from "react";
import { CERTAINTY_LABELS, NONE, STATUS_LABELS } from "@/lib/format";
import type { AppError, Certainty, Device, Monitor } from "@/lib/types";
import { cn } from "@/lib/utils";
import { Badge, Button, Dialog, Tip } from "./ui";

export function Panel({ title, actions, children, className, bodyClass }: { title?: ReactNode; actions?: ReactNode; children: ReactNode; className?: string; bodyClass?: string }) {
  return (
    <section className={cn("flex min-w-0 flex-col rounded border border-border bg-surface", className)}>
      {title && (
        <header className="flex h-9 shrink-0 items-center justify-between gap-2 border-b px-3">
          <h2 className="truncate text-xs font-semibold">{title}</h2>
          <div className="flex items-center gap-1">{actions}</div>
        </header>
      )}
      <div className={cn("min-h-0 flex-1 p-3", bodyClass)}>{children}</div>
    </section>
  );
}

/** Page frame: a compact toolbar and a scrolling body. */
export function Page({ title, actions, children, flush }: { title: string; actions?: ReactNode; children: ReactNode; flush?: boolean }) {
  return (
    <div className="flex h-full min-w-0 flex-col">
      <header className="flex min-h-11 shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-1 border-b bg-surface px-4 py-1.5">
        <h1 className="text-sm font-semibold">{title}</h1>
        <div className="flex flex-wrap items-center gap-1.5">{actions}</div>
      </header>
      <div className={cn("min-h-0 flex-1", flush ? "flex flex-col" : "overflow-y-auto p-4")}>{children}</div>
    </div>
  );
}

export function Empty({ icon: Icon = CircleHelp, title, children, action }: { icon?: LucideIcon; title: string; children?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex h-full min-h-28 flex-col items-center justify-center gap-1 p-4 text-center">
      <Icon className="mb-1 size-5 text-faint" aria-hidden />
      <p className="font-medium">{title}</p>
      {children && <div className="max-w-md text-xs text-muted">{children}</div>}
      {action && <div className="mt-2">{action}</div>}
    </div>
  );
}

export const Loading = ({ label = "Loading" }: { label?: string }) => (
  <div role="status" className="flex h-full min-h-20 items-center justify-center gap-2 text-muted">
    <LoaderCircle className="size-4 animate-spin" aria-hidden />
    {label}
  </div>
);

export function ErrorNote({ error, retry }: { error: AppError | string; retry?: () => void }) {
  return (
    <div role="alert" className="flex items-start gap-2 rounded border border-bad/40 bg-bad/8 px-3 py-2">
      <CircleAlert className="mt-px size-4 shrink-0 text-bad" aria-hidden />
      <span className="selectable min-w-0 flex-1 break-words">{typeof error === "string" ? error : error.message}</span>
      {retry && (
        <Button size="sm" onClick={retry}>
          Retry
        </Button>
      )}
    </div>
  );
}

export function Note({ children, tone = "neutral" }: { children: ReactNode; tone?: "neutral" | "warn" }) {
  const Icon = tone === "warn" ? TriangleAlert : CircleHelp;
  return (
    <div className="flex items-start gap-2 rounded border border-border bg-raised/50 px-3 py-2 text-xs text-muted">
      <Icon className={cn("mt-px size-3.5 shrink-0", tone === "warn" ? "text-warn" : "text-faint")} aria-hidden />
      <div className="min-w-0">{children}</div>
    </div>
  );
}

/** The three states of a query, in the order users meet them. */
export function Result<T>({ query, empty, children }: { query: { data?: T; error?: AppError; loading: boolean; reload: () => void }; empty?: ReactNode; children: (data: T) => ReactNode }) {
  if (query.error && query.data === undefined) return <ErrorNote error={query.error} retry={query.reload} />;
  if (query.data === undefined) return <Loading />;
  if (empty && Array.isArray(query.data) && query.data.length === 0) return <>{empty}</>;
  return <>{children(query.data)}</>;
}

const STATUS: Record<string, { icon: LucideIcon; tone: string; label: string }> = {
  online: { icon: CircleCheck, tone: "text-ok", label: STATUS_LABELS.online },
  uncertain: { icon: TriangleAlert, tone: "text-warn", label: STATUS_LABELS.uncertain },
  offline: { icon: CircleSlash, tone: "text-bad", label: STATUS_LABELS.offline },
  unknown: { icon: CircleHelp, tone: "text-faint", label: STATUS_LABELS.unknown },
  up: { icon: CircleCheck, tone: "text-ok", label: "Up" },
  degraded: { icon: TriangleAlert, tone: "text-warn", label: "Degraded" },
  down: { icon: CircleAlert, tone: "text-bad", label: "Down" },
  pending: { icon: Clock, tone: "text-faint", label: "Waiting for first check" },
  paused: { icon: CircleSlash, tone: "text-faint", label: "Paused" },
};

/** Status is always an icon shape plus a name, never colour alone. */
export function Status({ value, iconOnly, label }: { value: Device["status"] | Monitor["status"] | "paused"; iconOnly?: boolean; label?: string }) {
  const s = STATUS[value] ?? STATUS.unknown!;
  const text = label ?? s.label;
  return (
    <span className="inline-flex items-center gap-1.5 align-middle whitespace-nowrap" title={iconOnly ? text : undefined}>
      <s.icon className={cn("size-3.5 shrink-0", s.tone)} aria-hidden />
      {iconOnly ? <span className="sr-only">{text}</span> : text}
    </span>
  );
}

export function CertaintyBadge({ value, evidence }: { value: Certainty; evidence?: string }) {
  const badge = (
    <span tabIndex={evidence ? 0 : undefined}>
      <Badge tone={value === "confirmed" ? "ok" : value === "inferred" ? "warn" : "neutral"}>{CERTAINTY_LABELS[value]}</Badge>
    </span>
  );
  return evidence ? <Tip text={evidence}>{badge}</Tip> : badge;
}

export function Missing({ why }: { why?: string }) {
  const el = (
    <span tabIndex={why ? 0 : undefined} className={cn("text-faint", why && "underline decoration-dotted underline-offset-2")}>
      {NONE}
    </span>
  );
  return why ? <Tip text={why}>{el}</Tip> : el;
}

/** Only devices seen on the network can have a hidden address. For others it is simply unknown. */
export const macHidden = (d: Device, hidden: boolean | undefined) => Boolean(hidden && !d.mac && d.lastSeen !== null);

export const HiddenMac = () => (
  <Tip text="macOS does not show hardware addresses to apps without Apple's network topology entitlement. See Settings, Privacy.">
    <span tabIndex={0} className="inline-flex items-center gap-1 align-middle font-sans text-faint">
      <EyeOff className="size-3" aria-hidden />
      Hidden by macOS
    </span>
  </Tip>
);

/** Label and value rows. A missing value shows as n/a, optionally with the reason. */
export function Facts({ rows, className }: { rows: ([string, ReactNode, string?] | false | null)[]; className?: string }) {
  return (
    <dl className={cn("grid grid-cols-[minmax(7rem,auto)_1fr] gap-x-4 gap-y-1.5", className)}>
      {rows.map(
        (r) =>
          r && (
            <div key={r[0]} className="contents">
              <dt className="text-muted">{r[0]}</dt>
              <dd className="selectable min-w-0 break-words tabular-nums">{r[1] === null || r[1] === undefined || r[1] === "" ? <Missing why={r[2]} /> : r[1]}</dd>
            </div>
          ),
      )}
    </dl>
  );
}

export function Stat({ label, value, sub }: { label: string; value: ReactNode; sub?: ReactNode }) {
  return (
    <div className="min-w-0">
      <div className="truncate text-xs text-muted">{label}</div>
      <div className="truncate text-lg leading-6 font-semibold tabular-nums">{value}</div>
      {sub && <div className="truncate text-xs text-faint">{sub}</div>}
    </div>
  );
}

export function Progress({ done, total, label }: { done: number; total: number; label: string }) {
  return (
    <div role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={total} aria-valuenow={done} className="h-1.5 w-full overflow-hidden rounded bg-raised">
      <div className="h-full bg-accent-solid transition-[width]" style={{ width: `${total ? (done / total) * 100 : 0}%` }} />
    </div>
  );
}

export function Confirm({ open, title, body, action, onConfirm, onClose }: { open: boolean; title: string; body: ReactNode; action: string; onConfirm: () => unknown; onClose: () => void }) {
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            busy={busy}
            onClick={async () => {
              setBusy(true);
              await onConfirm();
              setBusy(false);
              onClose();
            }}
          >
            {action}
          </Button>
        </>
      }
    >
      <div className="text-muted">{body}</div>
    </Dialog>
  );
}

/** Current time, refreshed so relative times stay honest. */
export function useNow(every = 15000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const t = window.setInterval(() => setNow(Date.now()), every);
    return () => window.clearInterval(t);
  }, [every]);
  return now;
}

export const th = "h-7 px-2 text-left text-xs font-medium text-muted whitespace-nowrap";
export const td = "h-8 px-2 whitespace-nowrap";
export function Table({ head, children, className }: { head: ReactNode[]; children: ReactNode; className?: string }) {
  return (
    <div className={cn("overflow-x-auto", className)}>
      <table className="w-full border-collapse tabular-nums">
        <thead>
          <tr className="border-b">
            {head.map((h, i) => (
              <th key={i} scope="col" className={th}>
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className="[&>tr]:border-b [&>tr:last-child]:border-0">{children}</tbody>
      </table>
    </div>
  );
}

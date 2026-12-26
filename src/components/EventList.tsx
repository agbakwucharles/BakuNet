import { CircleAlert, Info, TriangleAlert } from "lucide-react";
import { dateTime } from "@/lib/format";
import type { NetEvent } from "@/lib/types";
import { useApp } from "@/store";

const ICON = {
  info: <Info className="text-faint" aria-label="Information" />,
  warning: <TriangleAlert className="text-warn" aria-label="Warning" />,
  error: <CircleAlert className="text-bad" aria-label="Problem" />,
};

export function EventList({ events, compact }: { events: NetEvent[]; compact?: boolean }) {
  const { openDevice, devices } = useApp();
  return (
    <ul className="divide-y">
      {events.map((e) => (
        <li key={e.id} className="flex items-start gap-2.5 py-1.5 [&_svg]:mt-0.5 [&_svg]:size-3.5 [&_svg]:shrink-0">
          {ICON[e.severity]}
          <div className="min-w-0 flex-1">
            {e.deviceId && devices?.some((d) => d.id === e.deviceId) ? (
              <button type="button" className="max-w-full truncate text-left hover:underline" onClick={() => openDevice(e.deviceId!)}>
                {e.title}
              </button>
            ) : (
              <div className={compact ? "truncate" : ""}>{e.title}</div>
            )}
            {e.detail && !compact && <div className="selectable text-xs break-words text-muted">{e.detail}</div>}
          </div>
          <time dateTime={new Date(e.ts).toISOString()} className="shrink-0 text-xs text-faint tabular-nums">
            {dateTime(e.ts)}
          </time>
        </li>
      ))}
    </ul>
  );
}

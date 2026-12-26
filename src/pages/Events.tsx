import { useDeferredValue, useState } from "react";
import { EventList } from "@/components/EventList";
import { Confirm, Empty, ErrorNote, Loading, Page, Result, Table, td } from "@/components/common";
import { Button, Input, Select, Tabs, TabsContent, TabsList } from "@/components/ui";
import { call } from "@/lib/api";
import { dateTime, EVENT_LABELS } from "@/lib/format";
import type { NetEvent, NotificationRecord } from "@/lib/types";
import { useQuery } from "@/lib/useQuery";
import { cn } from "@/lib/utils";
import { attempt } from "@/store";
import { ListTree } from "lucide-react";

const OUTCOMES: Record<string, string> = { sent: "Shown" };

function Log() {
  const [kind, setKind] = useState("");
  const [severity, setSeverity] = useState("");
  const [search, setSearch] = useState("");
  const [limit, setLimit] = useState(200);
  const text = useDeferredValue(search);
  const q = useQuery<NetEvent[]>("events_list", { query: { kind: kind || null, severity: severity || null, search: text, limit } }, { events: ["events"] });
  const [last, setLast] = useState<NetEvent[]>();
  if (q.data && q.data !== last) setLast(q.data);
  const rows = q.data ?? last;
  const filtered = Boolean(kind || severity || text);
  return (
    <div className="flex h-full flex-col">
      <div className="flex flex-wrap gap-2 border-b px-4 py-2">
        <Input type="search" aria-label="Search events" placeholder="Search events" value={search} onChange={(e) => setSearch(e.target.value)} className="w-60" />
        <Select label="Event type" value={kind} onChange={setKind} options={[{ value: "", label: "All types" }, ...Object.entries(EVENT_LABELS).map(([value, label]) => ({ value, label }))]} />
        <Select
          label="Severity"
          value={severity}
          onChange={setSeverity}
          options={[
            { value: "", label: "Any severity" },
            { value: "info", label: "Information" },
            { value: "warning", label: "Warning" },
            { value: "error", label: "Problem" },
          ]}
        />
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto px-4">
        {q.error && <ErrorNote error={q.error} retry={q.reload} />}
        {!rows ? (
          !q.error && <Loading />
        ) : rows.length === 0 ? (
          <Empty icon={ListTree} title={filtered ? "No events match" : "No events yet"}>
            {!filtered && "New devices, outages and changes on your network appear here."}
          </Empty>
        ) : (
          <>
            <EventList events={rows} />
            {rows.length >= limit && limit < 1000 && (
              <div className="py-3 text-center">
                <Button onClick={() => setLimit(1000)}>Show older events</Button>
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}

function Notifications() {
  const q = useQuery<NotificationRecord[]>("notifications_list", {}, { events: ["events"] });
  return (
    <Result query={q} empty={<Empty title="No notifications yet">Choose which events notify you in Settings, Notifications.</Empty>}>
      {(rows) => (
        <Table head={["Time", "Type", "Title", "Detail", "Result"]}>
          {rows.map((n) => (
            <tr key={n.id}>
              <td className={td}>{dateTime(n.ts)}</td>
              <td className={cn(td, "text-muted")}>{EVENT_LABELS[n.kind] ?? n.kind}</td>
              <td className={td}>{n.title}</td>
              <td className="px-2 py-1.5 text-muted">{n.body}</td>
              <td className={td}>{OUTCOMES[n.outcome] ?? n.outcome}</td>
            </tr>
          ))}
        </Table>
      )}
    </Result>
  );
}

export default function Events() {
  const [clearing, setClearing] = useState(false);
  return (
    <Page flush title="Network Events" actions={<Button onClick={() => setClearing(true)}>Clear history</Button>}>
      <Tabs defaultValue="events" className="flex min-h-0 flex-1 flex-col">
        <TabsList items={[{ value: "events", label: "Events" }, { value: "notifications", label: "Notification history" }]} />
        <TabsContent value="events" className="min-h-0 flex-1">
          <Log />
        </TabsContent>
        <TabsContent value="notifications" className="min-h-0 flex-1 overflow-y-auto px-2 py-2">
          <Notifications />
        </TabsContent>
      </Tabs>
      <Confirm open={clearing} title="Clear event history" action="Clear history" body="This deletes all events and the notification history. Devices, monitors and outages stay. This cannot be undone." onClose={() => setClearing(false)} onConfirm={() => attempt(() => call("events_clear"), "History cleared")} />
    </Page>
  );
}

import { X } from "lucide-react";
import type { ReactNode } from "react";
import { Group, Panel, Separator, useDefaultLayout } from "react-resizable-panels";
import { IconButton } from "./ui";

/** Main content with an optional, resizable detail pane. The split is remembered per view. */
export function SplitView({ id, side, title, onClose, actions, children, flush }: { id: string; side: ReactNode; title: ReactNode; onClose: () => void; actions?: ReactNode; children: ReactNode; flush?: boolean }) {
  const { defaultLayout, onLayoutChanged } = useDefaultLayout({ id: `split-${id}`, panelIds: side ? ["main", "side"] : ["main"], storage: localStorage });
  return (
    <Group orientation="horizontal" defaultLayout={defaultLayout} onLayoutChanged={onLayoutChanged} className="h-full">
      <Panel id="main" minSize="35%">
        {children}
      </Panel>
      {side && (
        <>
          <Separator className="w-px bg-border transition-colors hover:bg-accent focus-visible:bg-accent" />
          <Panel id="side" defaultSize="38%" minSize="25%">
            <aside className="flex h-full flex-col bg-surface">
              <div className="flex h-10 shrink-0 items-center gap-1 border-b pr-1.5 pl-3">
                <h2 className="min-w-0 flex-1 truncate font-semibold">{title}</h2>
                {actions}
                <IconButton label="Close details" onClick={onClose}>
                  <X />
                </IconButton>
              </div>
              <div className={flush ? "min-h-0 flex-1" : "min-h-0 flex-1 overflow-y-auto p-3"}>{side}</div>
            </aside>
          </Panel>
        </>
      )}
    </Group>
  );
}

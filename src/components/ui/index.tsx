// shadcn/ui-style primitives on Radix, kept in one file because each is only a few lines.
import { cva, type VariantProps } from "class-variance-authority";
import { Check, ChevronDown, LoaderCircle, X } from "lucide-react";
import { Checkbox as RxCheckbox, Dialog as RxDialog, DropdownMenu as RxMenu, Select as RxSelect, Slot, Switch as RxSwitch, Tabs as RxTabs, Tooltip as RxTooltip } from "radix-ui";
import { useId, type ComponentProps, type ReactNode } from "react";
import { cn } from "@/lib/utils";

const button = cva(
  "inline-flex shrink-0 items-center justify-center gap-1.5 rounded border font-medium whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-45 [&_svg]:size-3.5 [&_svg]:shrink-0",
  {
    variants: {
      variant: {
        default: "border-border bg-surface hover:bg-raised",
        primary: "border-transparent bg-accent-solid text-white hover:brightness-110",
        ghost: "border-transparent text-muted hover:bg-raised hover:text-foreground",
        danger: "border-border bg-surface text-bad hover:border-bad",
      },
      size: { md: "h-7 px-2.5", sm: "h-6 px-2 text-xs", icon: "size-7" },
    },
    defaultVariants: { variant: "default", size: "md" },
  },
);

type ButtonProps = ComponentProps<"button"> & VariantProps<typeof button> & { asChild?: boolean; busy?: boolean };
export function Button({ className, variant, size, asChild, busy, disabled, children, ...props }: ButtonProps) {
  const cls = cn(button({ variant, size }), className);
  if (asChild)
    return (
      <Slot.Root className={cls} {...props}>
        {children}
      </Slot.Root>
    );
  return (
    <button type="button" className={cls} disabled={disabled || busy} aria-busy={busy || undefined} {...props}>
      {busy && <LoaderCircle className="animate-spin" aria-hidden />}
      {children}
    </button>
  );
}

/** Icon-only button. The label is both the tooltip and the accessible name. */
export function IconButton({ label, side, children, ...props }: ButtonProps & { label: string; side?: "top" | "right" | "bottom" | "left" }) {
  return (
    <Tip text={label} side={side}>
      <Button variant="ghost" size="icon" aria-label={label} {...props}>
        {children}
      </Button>
    </Tip>
  );
}

const field = "w-full rounded border border-border bg-background px-2 placeholder:text-faint disabled:opacity-50 aria-invalid:border-bad";
export const Input = ({ className, ...props }: ComponentProps<"input">) => <input autoComplete="off" autoCapitalize="off" autoCorrect="off" spellCheck={false} className={cn(field, "h-7", className)} {...props} />;
export const Textarea = ({ className, ...props }: ComponentProps<"textarea">) => <textarea className={cn(field, "min-h-24 resize-y py-1.5", className)} {...props} />;

export function Field({ label, hint, error, children, className }: { label: string; hint?: ReactNode; error?: string | null; children: ReactNode; className?: string }) {
  return (
    <label className={cn("flex min-w-0 flex-col gap-1", className)}>
      <span className="text-xs font-medium text-muted">{label}</span>
      {children}
      {error ? <span className="text-xs text-bad">{error}</span> : hint ? <span className="text-xs text-faint">{hint}</span> : null}
    </label>
  );
}

/** Number input that only commits values inside its range. */
export function NumberInput({ value, onCommit, min, max, className, ...props }: { value: number; onCommit: (v: number) => void; min: number; max: number; className?: string } & Omit<ComponentProps<"input">, "value" | "min" | "max">) {
  const commit = (el: HTMLInputElement) => {
    const v = Number(el.value);
    if (el.value.trim() === "" || !Number.isFinite(v)) el.value = String(value);
    else {
      const next = Math.min(max, Math.max(min, Math.round(v)));
      el.value = String(next);
      if (next !== value) onCommit(next);
    }
  };
  return (
    <Input
      key={value}
      type="number"
      defaultValue={value}
      min={min}
      max={max}
      className={cn("w-24 tabular-nums", className)}
      onBlur={(e) => commit(e.currentTarget)}
      onKeyDown={(e) => e.key === "Enter" && commit(e.currentTarget)}
      {...props}
    />
  );
}

export interface Option {
  value: string;
  label: string;
}
const EMPTY = "__none";
export function Select({ value, onChange, options, className, label, disabled }: { value: string; onChange: (v: string) => void; options: Option[]; className?: string; label: string; disabled?: boolean }) {
  return (
    <RxSelect.Root value={value || EMPTY} onValueChange={(v) => onChange(v === EMPTY ? "" : v)} disabled={disabled}>
      <RxSelect.Trigger aria-label={label} className={cn("inline-flex h-7 min-w-0 items-center justify-between gap-2 rounded border border-border bg-surface px-2 text-left hover:bg-raised disabled:opacity-50", className)}>
        <span className="truncate">
          <RxSelect.Value />
        </span>
        <ChevronDown className="size-3.5 shrink-0 text-faint" aria-hidden />
      </RxSelect.Trigger>
      <RxSelect.Portal>
        <RxSelect.Content position="popper" sideOffset={4} className="z-60 max-h-(--radix-select-content-available-height) min-w-(--radix-select-trigger-width) overflow-hidden rounded border border-border bg-surface shadow-lg">
          <RxSelect.Viewport className="p-1">
            {options.map((o) => (
              <RxSelect.Item key={o.value} value={o.value || EMPTY} className="flex h-7 items-center gap-2 rounded pr-7 pl-2 outline-none data-[highlighted]:bg-raised">
                <RxSelect.ItemText>{o.label}</RxSelect.ItemText>
                <RxSelect.ItemIndicator className="absolute right-3">
                  <Check className="size-3.5 text-accent" aria-hidden />
                </RxSelect.ItemIndicator>
              </RxSelect.Item>
            ))}
          </RxSelect.Viewport>
        </RxSelect.Content>
      </RxSelect.Portal>
    </RxSelect.Root>
  );
}

export function Switch({ label, className, ...props }: ComponentProps<typeof RxSwitch.Root> & { label: string }) {
  return (
    <RxSwitch.Root aria-label={label} className={cn("inline-flex h-4.5 w-8 shrink-0 items-center rounded-full bg-strong transition-colors data-[state=checked]:bg-accent-solid disabled:opacity-45", className)} {...props}>
      <RxSwitch.Thumb className="block size-3.5 translate-x-0.5 rounded-full bg-white transition-transform data-[state=checked]:translate-x-4" />
    </RxSwitch.Root>
  );
}

export function Checkbox({ children, className, ...props }: ComponentProps<typeof RxCheckbox.Root> & { children?: ReactNode }) {
  const id = useId();
  return (
    <span className={cn("flex items-start gap-2", className)}>
      <RxCheckbox.Root id={id} className="mt-px flex size-4 shrink-0 items-center justify-center rounded-[3px] border border-strong bg-background data-[state=checked]:border-accent-solid data-[state=checked]:bg-accent-solid" {...props}>
        <RxCheckbox.Indicator>
          <Check className="size-3 text-white" strokeWidth={3} aria-hidden />
        </RxCheckbox.Indicator>
      </RxCheckbox.Root>
      {children && <label htmlFor={id}>{children}</label>}
    </span>
  );
}

export function Dialog({ open, onClose, title, description, children, footer, wide }: { open: boolean; onClose: () => void; title: string; description?: ReactNode; children?: ReactNode; footer?: ReactNode; wide?: boolean }) {
  return (
    <RxDialog.Root open={open} onOpenChange={(o) => !o && onClose()}>
      <RxDialog.Portal>
        <RxDialog.Overlay className="fixed inset-0 z-50 bg-black/55" />
        <RxDialog.Content
          {...(description ? {} : { "aria-describedby": undefined })}
          className={cn("fixed top-1/2 left-1/2 z-50 flex max-h-[88vh] w-[calc(100vw-3rem)] -translate-x-1/2 -translate-y-1/2 flex-col rounded-md border border-border bg-surface shadow-2xl", wide ? "max-w-2xl" : "max-w-md")}
        >
          <div className="flex items-start justify-between gap-3 border-b px-4 py-3">
            <div>
              <RxDialog.Title className="font-semibold">{title}</RxDialog.Title>
              {description && <RxDialog.Description className="mt-0.5 text-xs text-muted">{description}</RxDialog.Description>}
            </div>
            <RxDialog.Close asChild>
              <Button variant="ghost" size="icon" aria-label="Close" className="-my-1 -mr-1.5">
                <X />
              </Button>
            </RxDialog.Close>
          </div>
          {children && <div className="min-h-0 overflow-y-auto px-4 py-3">{children}</div>}
          {footer && <div className="flex justify-end gap-2 border-t px-4 py-2.5">{footer}</div>}
        </RxDialog.Content>
      </RxDialog.Portal>
    </RxDialog.Root>
  );
}

export const Tabs = RxTabs.Root;
export const TabsContent = ({ className, ...props }: ComponentProps<typeof RxTabs.Content>) => <RxTabs.Content className={cn("outline-none", className)} {...props} />;
export function TabsList({ items, className }: { items: { value: string; label: string; count?: number }[]; className?: string }) {
  return (
    <RxTabs.List className={cn("flex shrink-0 overflow-x-auto overflow-y-hidden border-b px-2 [scrollbar-width:none]", className)}>
      {items.map((t) => (
        <RxTabs.Trigger key={t.value} value={t.value} className="flex h-8 items-center gap-1.5 border-b-2 border-transparent px-2 whitespace-nowrap text-muted transition-colors hover:text-foreground data-[state=active]:border-accent data-[state=active]:text-foreground">
          {t.label}
          {Boolean(t.count) && <span className="text-xs text-faint tabular-nums">{t.count}</span>}
        </RxTabs.Trigger>
      ))}
    </RxTabs.List>
  );
}

export function Tip({ text, children, side }: { text: ReactNode; children: ReactNode; side?: "top" | "right" | "bottom" | "left" }) {
  return (
    <RxTooltip.Root>
      <RxTooltip.Trigger asChild>{children}</RxTooltip.Trigger>
      <RxTooltip.Portal>
        <RxTooltip.Content side={side} sideOffset={5} collisionPadding={8} className="z-70 max-w-72 rounded border border-border bg-raised px-2 py-1 text-xs shadow-lg">
          {text}
        </RxTooltip.Content>
      </RxTooltip.Portal>
    </RxTooltip.Root>
  );
}
export const TipProvider = ({ children }: { children: ReactNode }) => <RxTooltip.Provider delayDuration={350}>{children}</RxTooltip.Provider>;

export interface MenuItem {
  label: string;
  icon?: ReactNode;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
  separated?: boolean;
}
export function Menu({ trigger, items }: { trigger: ReactNode; items: MenuItem[] }) {
  return (
    <RxMenu.Root>
      <RxMenu.Trigger asChild>{trigger}</RxMenu.Trigger>
      <RxMenu.Portal>
        <RxMenu.Content align="end" sideOffset={4} collisionPadding={8} className="z-60 min-w-44 rounded border border-border bg-surface p-1 shadow-lg">
          {items.map((i) => (
            <div key={i.label}>
              {i.separated && <RxMenu.Separator className="my-1 h-px bg-border" />}
              <RxMenu.Item disabled={i.disabled} onSelect={i.onSelect} className={cn("flex h-7 items-center gap-2 rounded px-2 outline-none data-[disabled]:opacity-45 data-[highlighted]:bg-raised [&_svg]:size-3.5", i.danger && "text-bad")}>
                {i.icon}
                {i.label}
              </RxMenu.Item>
            </div>
          ))}
        </RxMenu.Content>
      </RxMenu.Portal>
    </RxMenu.Root>
  );
}

export function Badge({ children, tone = "neutral", className }: { children: ReactNode; tone?: "neutral" | "ok" | "warn" | "bad"; className?: string }) {
  const tones = { neutral: "text-muted", ok: "text-ok", warn: "text-warn", bad: "text-bad" };
  return <span className={cn("inline-flex h-4.5 items-center gap-1 rounded-[3px] border border-border bg-raised px-1.5 text-[11px] font-medium whitespace-nowrap [&_svg]:size-3", tones[tone], className)}>{children}</span>;
}

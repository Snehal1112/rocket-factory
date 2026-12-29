import { announcement, type HeaderStatus, versionLabel } from "@/lib/format";
import { cn } from "@/lib/utils";

const PILL: Record<HeaderStatus["level"], string> = {
  ok: "",
  warn: "border-attention text-attention",
  error: "border-destructive text-destructive",
};

const DOT: Record<HeaderStatus["level"], string> = {
  ok: "bg-success",
  warn: "bg-attention",
  error: "bg-destructive",
};

// The title, the version label, the status pill and the screen reader announcer.
export function Header({ status, version }: { status: HeaderStatus; version: unknown }) {
  const label = versionLabel(version);
  return (
    <header className="flex flex-wrap items-center justify-between gap-3 border-b pb-4">
      <div className="flex items-baseline gap-2.5">
        <img src="favicon.svg" alt="" className="size-7 self-center" />
        <h1 className="m-0 text-[22px] leading-none font-semibold tracking-[-0.025em] md:text-[27px]">
          Rocket <span className="text-brand">Factory</span>
        </h1>
        {label.text && (
          <span
            title={label.title}
            data-warn={label.warn}
            className={cn(
              "text-xs font-medium whitespace-nowrap",
              label.warn ? "text-attention" : "text-muted-foreground",
            )}
          >
            {label.text}
          </span>
        )}
      </div>
      <p
        data-level={status.level}
        className={cn(
          "m-0 inline-flex h-6 items-center gap-2 rounded-full border px-2.5 text-xs text-muted-foreground",
          PILL[status.level],
        )}
      >
        <span
          aria-hidden="true"
          className={cn("inline-block size-[7px] flex-none rounded-full", DOT[status.level])}
        />
        <span>{status.text}</span>
      </p>
      <p className="sr-only" role="status" aria-live="polite">
        {announcement(status)}
      </p>
    </header>
  );
}

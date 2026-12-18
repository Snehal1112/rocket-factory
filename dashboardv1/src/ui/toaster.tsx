import { useSyncExternalStore } from "react";

type Toast = { id: number; text: string };

const LIFETIME_MS = 4000;

let toasts: Toast[] = [];
let nextId = 1;
const listeners = new Set<() => void>();

function publish(next: Toast[]) {
  toasts = next;
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

// Shows a message for a few seconds. Sonner injects a style tag the CSP blocks, so this is our own.
export function toast(text: string) {
  const id = nextId++;
  publish([...toasts, { id, text }]);
  setTimeout(() => publish(toasts.filter((item) => item.id !== id)), LIFETIME_MS);
}

export function Toaster() {
  const items = useSyncExternalStore(subscribe, () => toasts);
  return (
    <div
      role="status"
      aria-live="polite"
      className="fixed right-4 bottom-4 z-50 flex flex-col gap-2"
    >
      {items.map((item) => (
        <div
          key={item.id}
          className="rounded-lg border bg-popover px-4 py-2 text-popover-foreground"
        >
          {item.text}
        </div>
      ))}
    </div>
  );
}

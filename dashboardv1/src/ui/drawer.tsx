import { XIcon } from "lucide-react";
import { type ComponentProps, type ReactNode, useEffect, useRef } from "react";
import { cn } from "@/lib/utils";
import { Button } from "@/ui/button";

type DrawerProps = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  // The accessible name of the panel. The visible title is a DrawerTitle inside.
  title: string;
  className?: string;
  children?: ReactNode;
};

// A side panel on the native dialog, at the right and the full height. The browser traps focus and
// handles Escape, and no library injects a style tag, which the CSP would block. The slide runs only
// when the user has not asked for less motion.
export function Drawer({ open, onOpenChange, title, className, children }: DrawerProps) {
  const ref = useRef<HTMLDialogElement>(null);

  useEffect(() => {
    const dialog = ref.current;
    if (!dialog || !open) return;
    const opener = document.activeElement;
    if (!dialog.open) dialog.showModal();
    return () => {
      if (dialog.open) dialog.close();
      // A panel that goes away without the browser's own close leaves the focus nowhere.
      if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
    };
  }, [open]);

  return (
    <dialog
      ref={ref}
      aria-label={title}
      onClose={() => onOpenChange(false)}
      onClick={(event) => {
        if (event.target === event.currentTarget) onOpenChange(false);
      }}
      className={cn(
        "fixed inset-y-0 right-0 left-auto m-0 h-dvh max-h-none w-[90vw] max-w-none rounded-none border-y-0 border-r-0 border-l bg-popover p-0 text-popover-foreground backdrop:bg-foreground/50 motion-safe:animate-drawer-in",
        className,
      )}
    >
      {children}
    </dialog>
  );
}

export function DrawerHeader({ className, ...props }: ComponentProps<"div">) {
  return <div className={cn("flex items-start justify-between gap-4", className)} {...props} />;
}

export function DrawerTitle({ className, ...props }: ComponentProps<"h2">) {
  return <h2 className={cn("text-base font-semibold", className)} {...props} />;
}

export function DrawerDescription({ className, ...props }: ComponentProps<"div">) {
  return <div className={cn("text-muted-foreground", className)} {...props} />;
}

// The close button of the panel, for the header.
export function DrawerClose({ onClose }: { onClose: () => void }) {
  return (
    <Button variant="ghost" size="icon" aria-label="Close" onClick={onClose}>
      <XIcon />
    </Button>
  );
}

import { type ComponentProps, useId } from "react";
import { cn } from "@/lib/utils";

// A native checkbox with its label, so a label click and the keyboard work without a script.
function Checkbox({
  className,
  label,
  ...props
}: Omit<ComponentProps<"input">, "type" | "id"> & { label: string }) {
  const id = useId();
  return (
    <div className="flex items-center gap-2">
      <input
        id={id}
        type="checkbox"
        data-slot="checkbox"
        className={cn("size-4 accent-primary disabled:opacity-50", className)}
        {...props}
      />
      <label htmlFor={id}>{label}</label>
    </div>
  );
}

export { Checkbox };

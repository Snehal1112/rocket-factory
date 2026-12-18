import type { StateView } from "@/api/types";
import { plural } from "@/lib/format";

// A notice for event log lines the server could not read, so a broken driver or a schema change is
// visible. A board error shows in the header status, as on the old page.
export function LogNotice({ state }: { state: Pick<StateView, "skipped_lines"> }) {
  const skipped = state.skipped_lines;
  if (skipped <= 0) return null;
  return (
    <p className="mt-3 text-attention">
      {skipped} event log {plural(skipped, "line", "lines")} skipped
    </p>
  );
}

import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useState } from "react";
import { ApiError } from "@/api/client";
import { toast } from "@/ui/toaster";

export type Write = {
  run: (work: () => Promise<string>) => Promise<void>;
  busy: boolean;
  error: ApiError | null;
};

// The text of a failed write: the stable code first, then the message.
export function writeErrorText(error: ApiError): string {
  return `${error.code}: ${error.message}`;
}

// Runs one write at a time. The work returns the toast text. After a success the board state is
// refreshed at once instead of waiting for the next poll.
export function useWrite(): Write {
  const client = useQueryClient();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  const run = useCallback(
    async (work: () => Promise<string>) => {
      setBusy(true);
      setError(null);
      try {
        toast(await work());
        void client.invalidateQueries({ queryKey: ["state"] });
      } catch (caught) {
        setError(
          caught instanceof ApiError
            ? caught
            : new ApiError("api_error", caught instanceof Error ? caught.message : "failed", 0),
        );
      } finally {
        setBusy(false);
      }
    },
    [client],
  );

  return { run, busy, error };
}

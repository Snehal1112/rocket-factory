import { ApiError, postApi } from "@/api/client";
import type { Job } from "@/api/types";
import { dialogBody, jobPathFor } from "@/lib/actions";
import { useWrite, type Write } from "./useWrite";

export type DirectKind = "retry" | "approve";

// The actions with no dialog: a retry and a plain approve. The approve sends the commit it saw.
export function useDirectAction(): Write & {
  start: (kind: DirectKind, job: Job, project: string) => Promise<void>;
} {
  const write = useWrite();
  const start = async (kind: DirectKind, job: Job, project: string) => {
    const path = jobPathFor(project, job.id, kind);
    if (!path) {
      await write.run(async () => {
        throw new ApiError("api_error", "The project or job id is not valid.", 0);
      });
      return;
    }
    if (kind === "retry") {
      await write.run(async () => {
        await postApi(path);
        return `Queued a retry of job ${job.id}`;
      });
      return;
    }
    const body = dialogBody("approve", { head: job.head });
    await write.run(async () => {
      await postApi(path, body);
      return `Approved job ${job.id}`;
    });
  };
  return { ...write, start };
}

import { useId, useState } from "react";
import { postApi } from "@/api/client";
import type { Project } from "@/api/types";
import { useWrite, writeErrorText } from "@/features/actions/useWrite";
import { buildCreateBody } from "@/lib/actions";
import { Button } from "@/ui/button";
import { Checkbox } from "@/ui/checkbox";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "@/ui/collapsible";
import { Input } from "@/ui/input";

const EMPTY = { spec: "", plans: "", model: "", slug: "" };

function Field({
  label,
  value,
  placeholder,
  onChange,
}: {
  label: string;
  value: string;
  placeholder: string;
  onChange: (value: string) => void;
}) {
  const id = useId();
  return (
    <label htmlFor={id} className="grid gap-1 text-xs text-muted-foreground">
      {label}
      <Input
        id={id}
        value={value}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
      />
    </label>
  );
}

// The New job panel. It needs a project that can take work, so a disabled one hides it.
export function NewJobPanel({
  project,
  onCreated,
}: {
  project: Project | null;
  onCreated?: (job: string) => void;
}) {
  const write = useWrite();
  const [fields, setFields] = useState(EMPTY);
  const [run, setRun] = useState(true);
  const [series, setSeries] = useState(true);
  const [oneJob, setOneJob] = useState(false);
  const [problem, setProblem] = useState("");
  if (!project || project.status === "disabled") return null;

  const set = (name: keyof typeof EMPTY) => (value: string) =>
    setFields((now) => ({ ...now, [name]: value }));

  const submit = async () => {
    const body = buildCreateBody({ ...fields, run, series, oneJob });
    if (typeof body.error === "string") {
      setProblem(body.error);
      return;
    }
    setProblem("");
    const path = `api/projects/${encodeURIComponent(project.name)}/jobs`;
    await write.run(async () => {
      const reply = (await postApi(path, body)) as { job?: unknown } | null;
      const job = typeof reply?.job === "string" ? reply.job : "";
      // The model stays: the same one is usually wanted for the next job.
      setFields((now) => ({ ...EMPTY, model: now.model }));
      onCreated?.(job);
      return `Created job ${job}`.trim();
    });
  };

  const shown = problem || (write.error ? writeErrorText(write.error) : "");

  return (
    <Collapsible className="mt-4 rounded-lg border bg-card px-3 py-2">
      <CollapsibleTrigger className="cursor-pointer font-medium">New job</CollapsibleTrigger>
      <CollapsibleContent className="mt-3 grid gap-3">
        <Field
          label="Spec path"
          value={fields.spec}
          placeholder="/abs/path/spec.md"
          onChange={set("spec")}
        />
        <Field
          label="Plans folder"
          value={fields.plans}
          placeholder="/abs/path/plans-folder"
          onChange={set("plans")}
        />
        <Field
          label="Model (optional)"
          value={fields.model}
          placeholder="sonnet"
          onChange={set("model")}
        />
        <Field
          label="Slug (optional)"
          value={fields.slug}
          placeholder="derived from the plans folder"
          onChange={set("slug")}
        />
        <Checkbox
          label="Run now"
          checked={run}
          onChange={(event) => setRun(event.target.checked)}
        />
        <Checkbox
          label="Run as series"
          checked={series}
          onChange={(event) => setSeries(event.target.checked)}
        />
        <Checkbox
          label="One job"
          checked={oneJob}
          onChange={(event) => setOneJob(event.target.checked)}
        />
        {shown ? (
          <p role="alert" className="text-destructive">
            {shown}
          </p>
        ) : null}
        <div>
          <Button type="button" variant="outline" disabled={write.busy} onClick={submit}>
            Create job
          </Button>
        </div>
      </CollapsibleContent>
    </Collapsible>
  );
}

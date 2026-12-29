import { useState } from "react";
import type { ChangeMessage } from "@/api/types";
import { Button } from "@/ui/button";

// A body over this many lines is cut until the user asks for the rest.
const BODY_LINES = 8;

const WAITING =
  "Not merged yet. These are the builders' notes. The commit message is written at merge.";

// One subject with its body. The text is a React child, so markup in it is shown as text.
function Message({ message }: { message: ChangeMessage }) {
  const [expanded, setExpanded] = useState(false);
  const lines = message.body.split("\n");
  const long = lines.length > BODY_LINES;
  const body = long && !expanded ? lines.slice(0, BODY_LINES).join("\n") : message.body;
  return (
    <div className="grid gap-1">
      <p className="font-semibold [overflow-wrap:anywhere]">{message.subject}</p>
      {body ? <p className="whitespace-pre-wrap [overflow-wrap:anywhere]">{body}</p> : null}
      {long ? (
        <div>
          <Button size="xs" variant="ghost" onClick={() => setExpanded(!expanded)}>
            {expanded ? "Show less" : "Show more"}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

// The message of a merged job, or the notes of a job that is not merged. Nothing without entries.
export function CommitMessage({ messages, source }: { messages: ChangeMessage[]; source: string }) {
  if (messages.length === 0) return null;
  return (
    <div className="grid gap-3 border-b p-3">
      {source === "branch" ? <p className="text-muted-foreground">{WAITING}</p> : null}
      {messages.map((message, index) => (
        // The entries are static and have no ids.
        // biome-ignore lint/suspicious/noArrayIndexKey: the list never reorders.
        <Message key={index} message={message} />
      ))}
    </div>
  );
}

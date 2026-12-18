import type { ReactNode } from "react";

const CODE = /`([^`]+)`/g;

// Plan text is Markdown, so `name` becomes a code element. Everything else stays plain text.
export function InlineCode({ text }: { text: string }) {
  const nodes: ReactNode[] = [];
  let last = 0;
  for (const match of text.matchAll(CODE)) {
    if (match.index > last) nodes.push(text.slice(last, match.index));
    nodes.push(
      <code key={match.index} className="rounded bg-muted px-1">
        {match[1]}
      </code>,
    );
    last = match.index + match[0].length;
  }
  if (last < text.length) nodes.push(text.slice(last));
  return <>{nodes}</>;
}

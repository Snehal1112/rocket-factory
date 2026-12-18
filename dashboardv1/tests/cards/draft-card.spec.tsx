import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { draftCardSchema } from "@/api/schemas";
import { DraftCardView } from "@/features/cards/DraftCard";

afterEach(cleanup);

function draft(overrides: Record<string, unknown> = {}) {
  return draftCardSchema.parse({
    slug: "my-draft",
    feature: "Add things",
    stage: "interviewing",
    created: "2026-12-01",
    updated_at: 0,
    seconds_since_update: 7200,
    ...overrides,
  });
}

describe("draft card", () => {
  it("a_stale_draft_shows_the_chip_and_commands", () => {
    render(
      <DraftCardView
        draft={draft({
          stale: true,
          detail: "It went quiet.",
          detail_file: "/tmp/why.md",
          spec_file: "/tmp/spec.md",
        })}
      />,
    );
    expect(screen.getByText("stale")).toBeTruthy();
    expect(screen.getByText("Interviewing")).toBeTruthy();
    expect(screen.getByText("2h 00m since the last change")).toBeTruthy();
    expect(screen.getByText("factory spec resume my-draft")).toBeTruthy();
    expect(screen.getByText("factory cancel my-draft")).toBeTruthy();
    expect(screen.getByText("Why")).toBeTruthy();
    expect(screen.getByText("It went quiet.")).toBeTruthy();
    expect(screen.getByText("/tmp/why.md")).toBeTruthy();
    expect(screen.getByText("/tmp/spec.md")).toBeTruthy();
    expect(screen.getByText("2026-12-01")).toBeTruthy();
  });

  it("a_draft_has_no_buttons", () => {
    render(<DraftCardView draft={draft({ issue: 12 })} />);
    // Only copy chips are buttons, and an issue draft has no resume command.
    const names = screen.getAllByRole("button").map((button) => button.textContent);
    expect(names).toEqual(["factory cancel my-draft"]);
    expect(screen.getByText("issue #12")).toBeTruthy();
    expect(screen.queryByText("stale")).toBeNull();
    expect(screen.queryByText("Why")).toBeNull();
  });

  it("an_unknown_draft_stage_shows_as_sent", () => {
    render(<DraftCardView draft={draft({ stage: "odd-stage" })} />);
    expect(screen.getByText("odd-stage")).toBeTruthy();
  });
});

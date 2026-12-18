import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { ErrorBanner } from "@/features/banner/ErrorBanner";
import { BudgetStrip } from "@/features/budget/BudgetStrip";

const usage = (limit: unknown, used: unknown, resetsAt = "2026-10-18T00:00:00Z") => ({
  dailyBudget: { limit, used, resetsAt },
});

afterEach(cleanup);

describe("budget strip", () => {
  it("the_budget_strip_changes_colour_at_80_and_100", () => {
    const level = (used: number) => {
      const { container, unmount } = render(<BudgetStrip usage={usage(100, used)} />);
      const value = container.querySelector("p")?.getAttribute("data-level");
      unmount();
      return value;
    };
    expect(level(0)).toBe("ok");
    expect(level(79)).toBe("ok");
    expect(level(80)).toBe("warn");
    expect(level(99)).toBe("warn");
    expect(level(100)).toBe("stop");
    expect(level(250)).toBe("stop");
  });

  it("says new runs are waiting at the limit and shows the UTC reset", () => {
    render(<BudgetStrip usage={usage(100, 100)} />);
    const text = screen.getByRole("status").textContent ?? "";
    expect(text).toContain("New runs are waiting");
    expect(text).toContain("2026-10-18 00:00 UTC");
  });

  it("formats counts and the share used", () => {
    render(<BudgetStrip usage={usage(5000000, 1234567)} />);
    const text = screen.getByRole("status").textContent ?? "";
    expect(text).toContain("1,234,567");
    expect(text).toContain("5,000,000");
    expect(text).toContain("24%");
  });

  it("the_budget_strip_is_hidden_without_a_limit", () => {
    for (const bad of [
      null,
      {},
      { dailyBudget: null },
      usage(0, 5),
      usage("x", 5),
      usage(100, -1),
    ]) {
      const { container, unmount } = render(<BudgetStrip usage={bad} />);
      expect(container.innerHTML).toBe("");
      unmount();
    }
  });

  it("keeps hostile text out of the strip", () => {
    const { container } = render(<BudgetStrip usage={usage(100, 50, "<img src=x onerror=1>")} />);
    expect(container.querySelector("img")).toBeNull();
    expect(container.textContent).not.toContain("<");
  });
});

describe("error banner", () => {
  it("shows the text with a Dismiss button", () => {
    let dismissed = false;
    render(
      <ErrorBanner
        error="token_rejected: bad token"
        onDismiss={() => {
          dismissed = true;
        }}
      />,
    );
    expect(screen.getByRole("alert").textContent).toContain("token_rejected: bad token");
    screen.getByRole("button", { name: "Dismiss" }).click();
    expect(dismissed).toBe(true);
  });

  it("is hidden without an error", () => {
    const { container } = render(<ErrorBanner error={null} onDismiss={() => {}} />);
    expect(container.innerHTML).toBe("");
  });
});

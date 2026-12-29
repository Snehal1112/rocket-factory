import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ComponentProps } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { LanePager } from "@/features/board/LanePager";

afterEach(cleanup);

function renderPager(props: Partial<ComponentProps<typeof LanePager>> = {}) {
  const onPage = vi.fn();
  render(<LanePager lane="Merged" place="top" page={2} pages={3} onPage={onPage} {...props} />);
  return onPage;
}
const previous = () => screen.getByRole("button", { name: "Go to previous page" });
const next = () => screen.getByRole("button", { name: "Go to next page" });

describe("LanePager", () => {
  it("the_arrows_ask_for_the_page_before_and_after", () => {
    const onPage = renderPager();
    expect(screen.getByText("Page 2 of 3")).toBeTruthy();
    fireEvent.click(previous());
    fireEvent.click(next());
    expect(onPage.mock.calls).toEqual([[1], [3]]);
  });

  it("an_arrow_at_the_end_is_off_and_does_nothing", () => {
    const first = renderPager({ page: 1 });
    expect(previous().getAttribute("aria-disabled")).toBe("true");
    expect(previous().hasAttribute("disabled")).toBe(false);
    expect(next().getAttribute("aria-disabled")).not.toBe("true");
    fireEvent.click(previous());
    expect(first).not.toHaveBeenCalled();
    cleanup();
    const last = renderPager({ page: 3 });
    expect(next().getAttribute("aria-disabled")).toBe("true");
    expect(previous().getAttribute("aria-disabled")).not.toBe("true");
    fireEvent.click(next());
    expect(last).not.toHaveBeenCalled();
  });

  it("one_page_draws_no_controls", () => {
    renderPager({ page: 1, pages: 1 });
    expect(screen.queryByRole("navigation")).toBeNull();
    expect(screen.queryByText(/^Page /)).toBeNull();
  });

  it("the_controls_name_the_lane_and_the_place", () => {
    renderPager({ place: "top" });
    expect(screen.getByRole("navigation", { name: "Merged pages, top" })).toBeTruthy();
    cleanup();
    renderPager({ place: "bottom" });
    expect(screen.getByRole("navigation", { name: "Merged pages, bottom" })).toBeTruthy();
  });

  it("only_the_top_text_is_announced", () => {
    renderPager({ place: "top" });
    expect(screen.getByText("Page 2 of 3").getAttribute("aria-live")).toBe("polite");
    cleanup();
    renderPager({ place: "bottom" });
    expect(screen.getByText("Page 2 of 3").getAttribute("aria-live")).toBeNull();
  });
});

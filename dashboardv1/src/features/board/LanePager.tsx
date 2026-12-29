import {
  Pagination,
  PaginationContent,
  PaginationItem,
  PaginationNext,
  PaginationPrevious,
} from "@/ui/pagination";

type Props = {
  // The lane title, for the label of the controls.
  lane: string;
  place: "top" | "bottom";
  page: number;
  pages: number;
  onPage: (page: number) => void;
};

// The arrows and the page text of one lane. A lane with one page has none.
export function LanePager({ lane, place, page, pages, onPage }: Props) {
  if (pages <= 1) return null;
  const atStart = page <= 1;
  const atEnd = page >= pages;
  return (
    <Pagination
      aria-label={`${lane} pages, ${place}`}
      className={place === "top" ? "mb-2" : "mt-3"}
    >
      <PaginationContent className="w-full justify-between">
        <PaginationItem>
          <PaginationPrevious
            aria-disabled={atStart || undefined}
            onClick={() => {
              if (!atStart) onPage(page - 1);
            }}
          />
        </PaginationItem>
        <PaginationItem>
          <span
            className="text-muted-foreground text-xs"
            aria-live={place === "top" ? "polite" : undefined}
          >
            Page {page} of {pages}
          </span>
        </PaginationItem>
        <PaginationItem>
          <PaginationNext
            aria-disabled={atEnd || undefined}
            onClick={() => {
              if (!atEnd) onPage(page + 1);
            }}
          />
        </PaginationItem>
      </PaginationContent>
    </Pagination>
  );
}

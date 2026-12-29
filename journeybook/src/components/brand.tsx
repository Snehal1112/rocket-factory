import type * as React from "react"

/**
 * The rocket-factory mark, drawn from `assets/logo/symbol.svg`.
 *
 * It is inlined rather than imported as a file for the same reason the fonts
 * are: this page ships as one HTML file opened from disk, so a `<img src>`
 * pointing at a sibling asset would resolve to nothing once the file is
 * emailed on. Keep it in step with the data URI in index.html.
 *
 * The colours are the light and dark pairs of the dashboard theme.
 */
export function BrandMark({
  className,
  ...props
}: React.ComponentProps<"svg">) {
  return (
    <svg
      viewBox="0 0 512 512"
      className={className}
      role="img"
      aria-label="rocket-factory"
      {...props}
    >
      <path
        className="fill-[#007040] dark:fill-[#20D897]"
        d="M448 64H298Q318 164 192 320Q348 194 448 214Z"
      />
      <path
        className="fill-[#171B1E] dark:fill-[#F1F5F5]"
        d="M271.87 121.37A166 166 0 1 0 390.63 240.13Q358.42 246.1 318.61 266.25A90 90 0 1 1 245.75 193.39Q265.9 153.58 271.87 121.37Z"
      />
    </svg>
  )
}

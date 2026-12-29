# rocket-factory logo

## Concept

The final mark is concept B: an open ink ring with a green shape launching out of it.
The ring is the factory, and the green shape starts inside it as a point and leaves as a finished, full-width product.

It uses two shapes, two concentric circles for the ring and one channel between the shapes.

## Scores

Scored from 1 (poor) to 5 (best).
These are the designer's own judgments from Chrome renders, not user testing.

| Concept | Simplicity | Originality | Legibility at 16px | Fit with core idea | Total |
| --- | --- | --- | --- | --- | --- |
| A: `rf` lettermark | 4 | 3 | 3 | 2 | 12 |
| B: launch ring | 4 | 4 | 4 | 3 | 15 |
| C: twin-track `r` | 4 | 4 | 4 | 5 | **17** |

The owner chose concept B, although concept C scores higher.
B has more movement. It shows a launch, but not connected stages.

## Files

| File | Use |
| --- | --- |
| `symbol.svg` | The mark on light backgrounds. |
| `symbol-mono.svg` | One color. It takes `currentColor` when inlined, and is black in an `<img>`. |
| `lockup.svg` | Mark and name on light backgrounds. |
| `lockup-reversed.svg` | Mark and name on its own dark background. |
| `favicon.svg` | Browser tab icon. It switches to the dark theme colors in dark mode. |
| `concepts/` | The three concepts. |
| `preview.html` | Open it in a browser to see every file at 16, 32, 64 and 256px, light and dark. |

## Where it is used

| Place | How |
| --- | --- |
| Classic dashboard | Serves `favicon.svg` from this folder as the tab icon and the header mark. |
| `dashboardv1` | Uses a copy in `dashboardv1/public/`. A test keeps the two files the same. |
| Journeybook | Draws the symbol in `brand.tsx` and holds the favicon as a data URI. Update both by hand. |
| Root `README.md` | Shows the lockups. |

## Colors

The palette comes from the dashboard theme in `dashboardv1/src/styles/tokens.css`, converted from oklch to hex.
It replaces the orange and navy of the first brief.

| Name | Hex | Theme token | Role |
| --- | --- | --- | --- |
| Green | `#007040` | `--brand` (light) | The launching shape on light backgrounds. |
| Ink | `#171B1E` | `--foreground` (light) | The ring and the name on light backgrounds. |
| Off-white | `#F8FAFB` | `--background` (light) | The preview page. |
| Mint | `#20D897` | `--brand` (dark) | The launching shape on dark backgrounds. |
| Light ink | `#F1F5F5` | `--foreground` (dark) | The ring and the name on dark backgrounds. |
| Dark | `#080B0B` | `--background` (dark) | The reversed background. |

## Font

Inter Bold (700), falling back to Helvetica, Arial and sans-serif.
**Convert the text to outlines before final use.** Until then the letter shapes depend on the fonts installed.

## Assumptions

- The name is always lowercase with a hyphen.
- `textLength` fixes the width of the name so that a fallback font cannot be clipped.
- The renders used a fallback font because Inter was not installed.
- In `preview.html`, a size is the height of the image.
- The dark ink artwork is not meant for dark backgrounds. Use the mono or reversed file there.
- No trademark or similar-logo search was done. Do one before public use.

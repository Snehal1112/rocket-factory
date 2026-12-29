# rocket-factory logo

## Concept

The final logo is concept B: an idea goes in, runs along the line, and launches.

- The circle is the idea, still raw.
- The track is the assembly line. It runs flat, then turns upward.
- The green shape is the finished code, already clear of the line.

The three shapes fill one square and are separated by the same gap of 40 units
on the 512 grid. The green shape is the only accent, because the launch is the point.

## Concepts and scores

Each score is from 1 (weak) to 5 (strong). They are the designer's own judgement,
not a user test.

| Concept | Simplicity | Originality | Legibility at 16px | Fit with the idea | Total |
| --- | --- | --- | --- | --- | --- |
| A. rf lettermark: the arm of the r runs through the f as a line | 5 | 2 | 4 | 2 | 13 |
| B. Idea, line, launch: a circle, a track and a launched shape | 4 | 4 | 5 | 5 | 18 |
| C. r on the line: an r made of segments that ends in a code chevron | 3 | 3 | 3 | 4 | 13 |

- A is clean, but it says little beyond the initials.
- B needs one line of explanation the first time, and it has no letter in it.
- C joins the letter, the line and code, but it can look like a road sign and its
  gaps blur at 16px.

## Colors

| Use | Light background | Dark background |
| --- | --- | --- |
| Accent (launched shape) | `#007040` | `#20d897` |
| Neutral (circle, track, name) | `#171b1e` | `#f1f5f5` |

The dark background in `lockup-reversed.svg` is `#171b1e`.

## Font

The name is set in Outfit SemiBold (weight 600), under the SIL Open Font License 1.1.
It is already converted to outlines, so no font needs to be installed.

## Files

| File | Use |
| --- | --- |
| `symbol.svg` | Symbol for light backgrounds |
| `lockup.svg` | Symbol and name for light backgrounds |
| `lockup-reversed.svg` | Symbol and name on a dark background |
| `symbol-mono.svg` | One color. It follows the text color when inlined in HTML, and is black in an `<img>` |
| `favicon.svg` | Redrawn for small sizes on a 32 unit grid. It follows the light or dark setting of the browser |
| `concepts/` | The three concepts that were scored |
| `preview.html` | Every file at 16, 32, 64 and 256px on light and dark |

Open `preview.html` in a browser straight from disk. It needs no server and no network.
If you move it, keep it next to the SVG files.

## Assumptions

- The name is always lowercase with a hyphen: `rocket-factory`.
- The palette keeps the dashboard's greens and neutrals, so the logo matches the product.
- The favicon has a smaller margin than the other files, so it stays large in a tab.
- Below about 24px, use `favicon.svg` instead of `symbol.svg`.
- Originality was judged by eye. No trademark search was done.

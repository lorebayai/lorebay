# brand

Lorebay's logo and mascot: a harbor seal above a water line and the
lowercase wordmark "lorebay" in Fraunces, in bay teal.

## Usage

| Need | File |
| --- | --- |
| Avatar on Slack, GitHub, X | `logo/export/lorebay-avatar-teal-1024.png`, or `-512` where uploads are limited |
| Avatar on another background | `lorebay-avatar-light-*`, `lorebay-avatar-dark-*`, `lorebay-avatar-transparent-*` |
| Mark alone, as a vector, on light backgrounds | `logo/src/lorebay-mark.svg` |
| Mark alone, as a vector, on dark backgrounds | `logo/src/lorebay-mark-dark.svg` |
| Logo with the name, on light backgrounds | `logo/export/lorebay-lockup-light.png`, or `logo/src/lorebay-lockup-light.svg` |
| Logo with the name, on dark backgrounds | `lorebay-lockup-dark` |
| Logo with the name, on bay teal or photos | `lorebay-lockup-white` |
| Mascot in the product | `mascot/export/<moment>.webp`, one per moment: `welcome`, `empty`, `loading`, `review`, `approved`, `offline`, `not-found`, `error`, `no-access`, `email-sent` |

Export a new pose at 720 px on the longest side, at WebP quality 90, with a
canvas ratio no wider than 720:508 and a 16 px transparent margin. Set the
pose's width and height in `src/brand/seal/seal.tsx` to the export dimensions.
Add the pose to DESIGN.md's list of moments in the same pull request.

## Invariants

- In the lockup the mark is 1.2× the font size, and the water line's bottom
  edge sits on the text baseline.
- Logo exports include the clear space that
  [DESIGN.md](../DESIGN.md#logo-and-illustration) requires.

## Docs

The rules for using the logo and the mascot are in
[DESIGN.md](../DESIGN.md#logo-and-illustration).

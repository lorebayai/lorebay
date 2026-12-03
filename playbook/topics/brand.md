# Brand

How app and UI library code applies Lorebay's design system. Imported by
every app's and `libs/ts/ui`'s `AGENTS.md`, beside the design system's
`DESIGN.md`, which sits beside the UI library and says what interfaces look
like.

- Colors, type, spacing, radii, shadows and motion must come from the tokens
  in the design system's `DESIGN.md`. Code must not hard-code a value a
  token covers.
- Code must use color roles, never the brand palette directly. A component
  names one role, and the active theme picks that role's light value or its
  `-dark` value.
- Fonts must load from the `@fontsource` npm packages, never from a font CDN,
  so a self-hosted Lorebay works offline.

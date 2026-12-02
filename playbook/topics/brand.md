# Brand

How web host and UI library code applies Lorebay's design system. Imported by
the `AGENTS.md` of every web host and UI library.

<!-- TODO(#344): link the design system once it lands in this repo. -->

- Colors, type, spacing, radii, shadows and motion must come from the design
  tokens that `@lorebay/ui/tokens` exports. Code must not hard-code a value
  a token covers.
- Code must use color roles, never the brand palette directly. A component
  names one role, and the active theme picks that role's light value or its
  `-dark` value.
- Fonts must load from the `@fontsource` npm packages, never from a font CDN,
  so a self-hosted Lorebay works offline.

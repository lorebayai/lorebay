import { readFileSync } from "node:fs";

const tokens = readFileSync(
  new URL("./src/styles/tokens.css", import.meta.url),
  "utf8",
);
const breakpoints = [
  ...tokens.matchAll(/--space-breakpoint-[\w-]+:\s*([^;]+);/g),
].map((match) => match[1].trim());
const duration = /\d+m?s\b/;
const easing = /(?<![\w-])(?:cubic-bezier|ease(?:-in|-out|-in-out)?|linear)\b/;

export default {
  ignoreFiles: ["src/styles/tokens.css"],
  rules: {
    "selector-pseudo-class-disallowed-list": ["dir"],
    "color-no-hex": true,
    "color-named": "never",
    "function-disallowed-list": [
      "rgb",
      "rgba",
      "hsl",
      "hsla",
      "hwb",
      "lab",
      "lch",
      "oklab",
      "oklch",
      "color",
    ],
    "declaration-property-value-disallowed-list": {
      transition: [duration, easing],
      "transition-duration": [duration],
      "transition-delay": [duration],
      animation: [duration, easing],
      "animation-duration": [duration],
      "animation-delay": [duration],
      "transition-timing-function": [easing],
      "animation-timing-function": [easing],
    },
    "media-feature-name-value-allowed-list": {
      width: breakpoints,
      "min-width": breakpoints,
      "max-width": breakpoints,
    },
  },
};

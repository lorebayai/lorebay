import { readFileSync } from "node:fs";

const tokens = readFileSync(
  new URL("../ui/src/styles/tokens.css", import.meta.url),
  "utf8",
);
const exceptions = JSON.parse(
  readFileSync(new URL("./design-exceptions.json", import.meta.url), "utf8"),
);
const breakpoints = [
  ...tokens.matchAll(/--space-breakpoint-[\w-]+:\s*([^;]+);/g),
].map((match) => match[1].trim());
const duration = /\d+m?s\b/;
const easing = /(?<![\w-])(?:cubic-bezier|ease(?:-in|-out|-in-out)?|linear)\b/;
const pageWidth =
  /^(?:(?:[4-9]\d{2}|[1-9]\d{3,})(?:\.\d+)?px|(?:2[5-9]|[3-9]\d|\d{3,})(?:\.\d+)?rem|var\(--(?!(?:space-(?:reading|dialog|content)-max|page-column)).*width.*\))$/i;
const customFontSize = /^(?!inherit$|var\(--type-).+/i;
const gradient = /(?:repeating-)?(?:linear|radial|conic)-gradient\(/i;
const badFontWeight = /^(?:[123789]00|650|bold|bolder|lighter)$/i;

const baseDeclarations = {
  transition: [duration, easing],
  "transition-duration": [duration],
  "transition-delay": [duration],
  animation: [duration, easing],
  "animation-duration": [duration],
  "animation-delay": [duration],
  "transition-timing-function": [easing],
  "animation-timing-function": [easing],
};

const screenDeclarations = {
  "page-width": {
    "max-inline-size": [pageWidth],
    "max-width": [pageWidth],
  },
  "font-size": {
    "font-size": [customFontSize],
  },
  "text-transform": {
    "text-transform": ["uppercase", "capitalize"],
  },
  "surface-gradient": {
    background: [gradient],
    "background-image": [gradient],
  },
  "font-weight": {
    "font-weight": [badFontWeight],
  },
};

function declarationsWithout(skip = new Set()) {
  const rules = { ...baseDeclarations };
  for (const [name, entries] of Object.entries(screenDeclarations)) {
    if (!skip.has(name)) Object.assign(rules, entries);
  }
  return rules;
}

const skippedByFile = new Map();
for (const name of Object.keys(screenDeclarations)) {
  for (const file of exceptions[name] ?? []) {
    const set = skippedByFile.get(file) ?? new Set();
    set.add(name);
    skippedByFile.set(file, set);
  }
}

export default {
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
    "declaration-property-value-disallowed-list": baseDeclarations,
    "media-feature-name-value-allowed-list": {
      width: breakpoints,
      "min-width": breakpoints,
      "max-width": breakpoints,
    },
  },
  overrides: [
    {
      files: ["src/views/**/*.css", "src/shell/**/*.css", "src/next/**/*.css"],
      rules: {
        "property-disallowed-list": [
          "backdrop-filter",
          "-webkit-backdrop-filter",
        ],
        "declaration-property-value-disallowed-list": declarationsWithout(),
      },
    },
    ...[...skippedByFile.entries()].map(([file, skip]) => ({
      files: [file],
      rules: {
        ...(skip.has("surface-gradient")
          ? { "property-disallowed-list": null }
          : {}),
        "declaration-property-value-disallowed-list": declarationsWithout(skip),
      },
    })),
  ],
};

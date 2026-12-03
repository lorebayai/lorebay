import { defineConfig } from "eslint/config";
import reactHooks from "eslint-plugin-react-hooks";
import tseslint from "typescript-eslint";
import { typescriptConfig } from "../../../eslint.base.js";

function restrictedImports(layers = []) {
  return [
    "error",
    {
      patterns: [
        {
          regex: "^next(?:/|$)|^@ui-sdk/core/internal(?:/|$)",
          message: "Use framework-independent parts and public ui-sdk entries.",
        },
        ...(layers.length
          ? [
              {
                regex: `(?:^|/)(?:${layers.join("|")})(?:/|$)`,
                message:
                  "Import only from this layer or a foundation above it.",
              },
            ]
          : []),
      ],
    },
  ];
}

const blockLayer = "blocks";
const productLayer = "product";

export default defineConfig([
  { ignores: ["storybook-static/**", "src/styles/tokens.ts"] },
  typescriptConfig(import.meta.dirname),
  reactHooks.configs.flat.recommended,
  {
    files: ["stylelint.config.js"],
    extends: [tseslint.configs.disableTypeChecked],
  },
  { rules: { "no-restricted-imports": restrictedImports() } },
  ...[
    {
      files: ["src/styles/**", "src/icon/**"],
      layers: [
        "brand",
        "primitives",
        "patterns",
        blockLayer,
        "marketing",
        productLayer,
      ],
    },
    {
      files: ["src/brand/**"],
      layers: ["primitives", "patterns", blockLayer, "marketing", productLayer],
    },
    {
      files: ["src/primitives/**"],
      layers: ["patterns", blockLayer, "marketing", productLayer],
    },
    {
      files: ["src/patterns/**"],
      layers: [blockLayer, "marketing", productLayer],
    },
    { files: ["src/blocks/**"], layers: ["marketing", productLayer] },
    { files: ["src/marketing/**"], layers: [productLayer] },
  ].map(({ files, layers }) => ({
    files,
    rules: { "no-restricted-imports": restrictedImports(layers) },
  })),
]);

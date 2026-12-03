import { defineConfig } from "eslint/config";
import { typescriptConfig } from "../../../eslint.base.js";

const nextImport =
  "Take links through ui-sdk's render prop instead of importing Next.js.";

export default defineConfig([
  typescriptConfig(import.meta.dirname),
  {
    rules: {
      "no-restricted-imports": [
        "error",
        {
          paths: [{ name: "next", message: nextImport }],
          patterns: [{ group: ["next/*"], message: nextImport }],
        },
      ],
    },
  },
]);

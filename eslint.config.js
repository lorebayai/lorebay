import { defineConfig, globalIgnores } from "eslint/config";
import tseslint from "typescript-eslint";
import { restrictedImports } from "./eslint.base.js";

export default defineConfig([
  globalIgnores([
    ".moon/cache/",
    ".worktrees/",
    "target/",
    "**/.next/",
    "**/out/",
  ]),
  tseslint.configs.strict,
  {
    languageOptions: {
      parserOptions: { tsconfigRootDir: import.meta.dirname },
    },
    rules: { "no-restricted-imports": restrictedImports() },
  },
]);

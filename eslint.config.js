import { globSync } from "node:fs";
import { dirname } from "node:path";
import { defineConfig, globalIgnores } from "eslint/config";
import tseslint from "typescript-eslint";
import { restrictedImports } from "./eslint.base.js";

// Projects run typed lint separately; loading every program here exceeds the default heap.
const projectDirectories = globSync(
  [
    "apps/*/eslint.config.js",
    "libs/*/*/eslint.config.js",
    "services/*/eslint.config.js",
    "tests/*/eslint.config.js",
    "tools/*/eslint.config.js",
  ],
  { cwd: import.meta.dirname },
).map((config) => `${dirname(config)}/`);

export default defineConfig([
  globalIgnores([
    ".agents/skills/",
    ".claude/skills/",
    ".moon/cache/",
    ".worktrees/",
    "target/",
    ...projectDirectories,
  ]),
  tseslint.configs.strict,
  {
    languageOptions: {
      parserOptions: { tsconfigRootDir: import.meta.dirname },
    },
    rules: { "no-restricted-imports": restrictedImports() },
  },
]);

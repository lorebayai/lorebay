import { defineConfig, globalIgnores } from "eslint/config";
import tseslint from "typescript-eslint";

export function restrictedImports(patterns = []) {
  return [
    "error",
    {
      patterns: [
        {
          group: ["@ui-sdk/*"],
          message: "Import Lorebay components from @lorebay/ui instead.",
        },
        ...patterns,
      ],
    },
  ];
}

export function typescriptConfig(tsconfigRootDir) {
  return defineConfig([
    globalIgnores([".next/", "out/"]),
    tseslint.configs.strictTypeChecked,
    {
      languageOptions: {
        parserOptions: {
          projectService: true,
          tsconfigRootDir,
        },
      },
      rules: { "no-restricted-imports": restrictedImports() },
    },
    {
      files: ["eslint.config.js"],
      extends: [tseslint.configs.disableTypeChecked],
    },
  ]);
}

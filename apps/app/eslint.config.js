import { interfaceText } from "@lorebay/ui/eslint";
import { defineConfig, globalIgnores } from "eslint/config";
import { typescriptConfig } from "../../eslint.base.js";

export default defineConfig([
  globalIgnores(["next-env.d.ts"]),
  typescriptConfig(import.meta.dirname),
  ...interfaceText(),
]);

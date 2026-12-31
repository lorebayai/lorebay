import { defineConfig, globalIgnores } from "eslint/config";
import { typescriptConfig } from "../../eslint.base.js";

export default defineConfig([
  globalIgnores(["build/", ".docusaurus/"]),
  typescriptConfig(import.meta.dirname),
]);

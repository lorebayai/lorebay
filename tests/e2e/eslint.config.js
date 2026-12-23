import { defineConfig } from "eslint/config";
import { typescriptConfig } from "../../eslint.base.js";

export default defineConfig([
  typescriptConfig(import.meta.dirname),
  {
    rules: {
      "no-restricted-properties": [
        "error",
        {
          property: "waitForTimeout",
          message: "Wait for what the page shows, not for a time.",
        },
        { property: "skip", message: "Fix or delete the test." },
        { property: "fixme", message: "Fix or delete the test." },
        { property: "fail", message: "Fix or delete the test." },
        { property: "slow", message: "Fix or delete the test." },
      ],
    },
  },
]);

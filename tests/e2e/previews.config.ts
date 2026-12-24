import { fileURLToPath } from "node:url";

import { defineConfig, devices } from "@playwright/test";

import { ensureReactServerCondition } from "./src/config";
import type { TargetOptions } from "./src/fixtures";
import { lorebayd } from "./src/lorebayd/target";

ensureReactServerCondition();

export default defineConfig<object, TargetOptions>({
  fullyParallel: false,
  workers: 1,
  timeout: 120_000,
  forbidOnly: !!(process.env.CI || process.env.GITHUB_ACTIONS),
  reporter: [
    ["list"],
    [fileURLToPath(new URL("src/reporter.ts", import.meta.url))],
  ],
  globalSetup: "./src/previews/start.ts",
  projects: [
    {
      name: "chrome",
      testDir: fileURLToPath(new URL("src/previews", import.meta.url)),
      use: {
        ...devices["Desktop Chrome"],
        channel: "chrome",
        trace: "retain-on-failure",
        target: lorebayd,
      },
    },
  ],
});

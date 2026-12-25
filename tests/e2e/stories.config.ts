import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "src/stories",
  fullyParallel: true,
  workers: "100%",
  // The nightly runs moon with CI unset, so GITHUB_ACTIONS marks a CI run too.
  forbidOnly: !!(process.env.CI || process.env.GITHUB_ACTIONS),
  reporter: "dot",
  projects: [
    {
      name: "story-sweep",
      use: {
        ...devices["Desktop Chrome"],
        locale: "en-US",
        // Playwright's Chromium refuses clipboard writes unless granted; browsers allow them on a click.
        permissions: ["clipboard-write"],
      },
    },
  ],
});

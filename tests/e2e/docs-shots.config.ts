import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "src/docs-shots",
  fullyParallel: true,
  workers: "100%",
  // The nightly runs moon with CI unset, so GITHUB_ACTIONS marks a CI run too.
  forbidOnly: !!(process.env.CI || process.env.GITHUB_ACTIONS),
  reporter: "dot",
  projects: [
    {
      name: "docs-shots",
      use: {
        ...devices["Desktop Chrome"],
        locale: "en-US",
        reducedMotion: "reduce",
      },
    },
  ],
});

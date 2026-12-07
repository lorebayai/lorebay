import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "src/stories",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: "dot",
  projects: [
    {
      name: "story-sweep",
      use: {
        ...devices["Desktop Chrome"],
        // Playwright's Chromium refuses clipboard writes unless granted; browsers allow them on a click.
        permissions: ["clipboard-write"],
      },
    },
  ],
});

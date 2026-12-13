import { fileURLToPath } from "node:url";

import { defineConfig, devices } from "@playwright/test";

import type { TargetOptions } from "./fixtures";
import type { Target } from "./target";

/** The Core journeys' target, and optionally a host's own target with the folder of its journeys. */
export type CoreConfigOptions =
  | {
      readonly core: Target;
      readonly host?: undefined;
      readonly specs?: undefined;
    }
  | { readonly core: Target; readonly host: Target; readonly specs: string };

/** Builds a config with project `core`, this package's journeys, and project `host`, a host's journeys in `specs`. */
export function coreConfig({ core, host, specs }: CoreConfigOptions) {
  return defineConfig<object, TargetOptions>({
    fullyParallel: true,
    // A journey signs people in through the pages, the CLI and the consent page, which outlasts the 30-second default.
    timeout: 120_000,
    // The nightly runs moon with CI unset, so GITHUB_ACTIONS marks a CI run too.
    forbidOnly: !!(process.env.CI || process.env.GITHUB_ACTIONS),
    reporter: [
      ["list"],
      [fileURLToPath(new URL("reporter.ts", import.meta.url))],
    ],
    use: { ...devices["Desktop Chrome"], trace: "retain-on-failure" },
    projects: [
      {
        name: "core",
        testDir: fileURLToPath(new URL("journeys", import.meta.url)),
        use: { target: core },
      },
      ...(host
        ? [{ name: "host", testDir: specs, use: { target: host } }]
        : []),
    ],
  });
}

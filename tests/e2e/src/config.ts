import { fileURLToPath } from "node:url";

import { defineConfig, devices } from "@playwright/test";

import type { TargetOptions } from "./fixtures";
import { coreTimers, type Facts, type Target } from "./target";

/** The Core journeys' target, and optionally a host's own target with the folder of its journeys. */
export type CoreConfigOptions =
  | {
      readonly core: Target;
      readonly host?: undefined;
      readonly specs?: undefined;
    }
  | { readonly core: Target; readonly host: Target; readonly specs: string };

function checkTimers(target: { readonly facts?: Partial<Facts> }): void {
  const timers = target.facts?.timers;
  if (!timers) {
    throw new Error(`The journey target sets no ${coreTimers[0]}`);
  }
  for (const key of coreTimers) {
    const value = timers[key];
    if (!Number.isInteger(value) || value < 1_000) {
      throw new Error(`The journey target sets no ${key}`);
    }
  }
  if (timers["tasks.advanced.quiet_early"] > timers["tasks.quiet"]) {
    throw new Error("tasks.advanced.quiet_early must not exceed tasks.quiet");
  }
  if (
    timers["agents.advanced.flag_unused_after"] >=
    timers["agents.disconnect_unused_after"]
  ) {
    throw new Error(
      "agents.advanced.flag_unused_after must be shorter than agents.disconnect_unused_after",
    );
  }
}

/** Ensures workers resolve `@lorebay/web`'s server-only adapter entry point. */
export function ensureReactServerCondition(): void {
  const condition = "--conditions=react-server";
  const nodeOptions = process.env.NODE_OPTIONS;
  if (!nodeOptions?.split(/\s+/).includes(condition)) {
    process.env.NODE_OPTIONS = nodeOptions
      ? `${nodeOptions} ${condition}`
      : condition;
  }
}

/** Builds a config with project `core`, this package's journeys, and project `host`, a host's journeys in `specs`. */
export function coreConfig({ core, host, specs }: CoreConfigOptions) {
  checkTimers(core);
  if (host) checkTimers(host);
  ensureReactServerCondition();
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
    use: {
      ...devices["Desktop Chrome"],
      locale: "en-US",
      trace: "retain-on-failure",
    },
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

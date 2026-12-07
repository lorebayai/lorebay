import type {
  FullResult,
  Reporter,
  TestCase,
  TestResult,
} from "@playwright/test/reporter";

/** Lists every absent branch a journey ran, and fails the run when the target lacks a capability it expects. */
export default class CapabilityReporter implements Reporter {
  private readonly absent = new Map<string, Set<string>>();
  private readonly missing = new Set<string>();

  onTestEnd(test: TestCase, result: TestResult): void {
    for (const { type, description } of result.annotations) {
      if (description === undefined) continue;
      if (type === "missing") this.missing.add(description);
      if (type !== "absent") continue;
      const title = test.titlePath().filter(Boolean).join(" › ");
      const capabilities = this.absent.get(title) ?? new Set<string>();
      capabilities.add(description);
      this.absent.set(title, capabilities);
    }
  }

  onEnd(): Promise<{ status: FullResult["status"] } | undefined> {
    for (const [title, capabilities] of this.absent) {
      console.log(`Absent branch: ${[...capabilities].join(", ")} · ${title}`);
    }
    if (this.missing.size === 0) return Promise.resolve(undefined);
    console.log(
      `The target lacks capabilities it expects: ${[...this.missing].join(", ")}`,
    );
    return Promise.resolve({ status: "failed" });
  }
}

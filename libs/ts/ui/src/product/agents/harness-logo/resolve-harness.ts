import { findTool } from "../../../brand/vendor-mark/vendors";

export function resolveHarness(harness?: string) {
  const name = harness?.trim() || "Custom client";
  const match = findTool(name);
  return { name: match?.name ?? name, mark: match?.mark };
}

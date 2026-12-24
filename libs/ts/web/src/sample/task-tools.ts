import { world } from "@lorebay/ui/story-data";

const agentTools = new Map(
  world.agents.map(({ name, harness }) => [name, harness]),
);
const toolFields = [
  ["agent", "harness"],
  ["who", "harness"],
  ["author", "harness"],
  ["name", "harness"],
  ["claimedBy", "claimHarness"],
  ["headlineBy", "headlineByHarness"],
  ["failureBy", "failureByHarness"],
  ["actor", "actorHarness"],
] as const;
const equipped = new WeakMap<object, unknown>();

// A server sends each record its agent's tool; the samples take it from the shared cast.
export function withTools<T>(value: T): T {
  if (typeof value !== "object" || value === null || "$$typeof" in value)
    return value;
  const known = equipped.get(value);
  if (known) return known as T;
  const copy: unknown = Array.isArray(value)
    ? value.map((item: unknown) => withTools(item))
    : Object.getPrototypeOf(value) === Object.prototype
      ? withRecordTools(value as Record<string, unknown>)
      : value;
  equipped.set(value, copy);
  return copy as T;
}

function withRecordTools(value: Record<string, unknown>) {
  const record = Object.fromEntries(
    Object.entries(value).map(([key, field]) => [key, withTools(field)]),
  );
  for (const [field, toolField] of toolFields) {
    const name = record[field];
    if (typeof name !== "string") continue;
    if (field === "name" && record.kind !== "agent") continue;
    const tool = agentTools.get(name);
    if (tool) record[toolField] = tool;
  }
  return record;
}

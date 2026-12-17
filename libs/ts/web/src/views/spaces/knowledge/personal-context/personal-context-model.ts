import type { ActionResult } from "../../../../shell/action-result";

export const personalContextLimit = 2000;

type Person = { id: string; name: string };

export type PersonalContextAgent = {
  kind: "agent";
  id: string;
  name: string;
  vendor?: { code?: string; name: string };
};

export type PersonalContextWriter =
  ({ kind: "person" } & Person) | PersonalContextAgent;

export type PersonalContextDocument = {
  revision: string;
  text: string | null;
  writer: PersonalContextWriter | null;
  approvedBy: Person | null;
  updatedAt: string | null;
  disclosure: string;
};

export type PersonalContextRemoval = {
  kind: "secret" | "hidden";
  count: number;
  line: number;
};

type Based = { revision: string };

/** Reads and writes one person's text in one space. A rejected promise means no answer came back. */
export type PersonalContextSource = {
  read: (signal: AbortSignal) => Promise<ActionResult<PersonalContextDocument>>;
  /** `removed` outlives the read that follows a save, so the warning shows over the fresh text. */
  save: (
    input: Based & { text: string },
  ) => Promise<ActionResult<{ removed: readonly PersonalContextRemoval[] }>>;
  previewDelete: (input: Based) => Promise<ActionResult<{ effect: string }>>;
  delete: (input: Based) => Promise<ActionResult>;
};

/** "clear" is a writer in an archived or held space. `reason` says why the rest is missing. */
export type PersonalContextAccess =
  { kind: "write" } | { kind: "clear" | "read"; reason: string };

export function normalizeText(text: string) {
  return text.replace(/\r\n?/gu, "\n");
}

export function characterCount(text: string) {
  return Array.from(normalizeText(text)).length;
}

export function hasText(text: string) {
  return /\P{White_Space}/u.test(text);
}

export function textProblem(text: string) {
  const count = characterCount(text);
  if (count > personalContextLimit)
    return `Personal context is ${count.toLocaleString("en-US")} characters. The limit is ${personalContextLimit.toLocaleString("en-US")}.`;
}

export function removalSentence({ kind, count, line }: PersonalContextRemoval) {
  const amount = String(count);
  const place = `on line ${String(line)}.`;
  return kind === "hidden"
    ? `${amount} hidden ${count === 1 ? "character" : "characters"} removed ${place}`
    : `${amount} ${count === 1 ? "secret" : "secrets"} removed from Personal context ${place} Rotate ${count === 1 ? "it" : "them"}.`;
}

import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { WebMessageKey } from "../../../../../messages";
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

export type PersonalContextProposal = {
  id: string;
  text: string;
  writer: PersonalContextAgent;
  createdAt: string;
};

export type PersonalContextDocument = {
  revision: string;
  text: string | null;
  proposal?: PersonalContextProposal;
  writer: PersonalContextWriter | null;
  approvedBy: Person | null;
  updatedAt: string | null;
  disclosure: string;
};

export type PersonalContextRemoval = {
  field: "text" | "summary";
  kind: "secret" | "hidden";
  count: number;
  line: number;
};

/** Lines picked from Personal context to propose as a Knowledge entry. Line numbers count from 1 and include both ends. */
export type PersonalContextShare = {
  revision: string;
  firstLine: number;
  lastLine: number;
  path: string;
  summary: string;
};

export type PersonalContextSharePreview = {
  name: string;
  path: string;
  summary: string;
  body: string;
  audience: string;
  removed: readonly PersonalContextRemoval[];
};

export type PersonalContextResult<T = undefined> =
  | { ok: true; value: T }
  | {
      ok: false;
      code: string;
      detail?: string;
      messageKey?: WebMessageKey;
      fields?: Partial<Record<"path" | "summary", string>>;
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
  approve: (input: Based & { proposal: string }) => Promise<ActionResult>;
  decline: (input: Based & { proposal: string }) => Promise<ActionResult>;
  previewShare: (
    input: PersonalContextShare,
  ) => Promise<PersonalContextResult<PersonalContextSharePreview>>;
  share: (input: PersonalContextShare) => Promise<PersonalContextResult>;
};

/** "clear" is a writer in an archived or held space. `reason` says why the rest is missing. */
export type PersonalContextAccess =
  { kind: "write" } | { kind: "clear" | "read"; reason: string };

export function normalizeText(text: string) {
  return text.replace(/\r\n?/gu, "\n");
}

export function linesOf(text: string) {
  const lines = normalizeText(text).split("\n");
  return lines.length > 1 && lines.at(-1) === "" ? lines.slice(0, -1) : lines;
}

export function textIn(text: string, first: number, last: number) {
  return linesOf(text)
    .slice(first - 1, last)
    .join("\n");
}

export function withoutLines(text: string, first: number, last: number) {
  const lines = normalizeText(text).split("\n");
  const kept = [...lines.slice(0, first - 1), ...lines.slice(last)].join("\n");
  return hasText(kept) ? kept : null;
}

export function characterCount(text: string) {
  return Array.from(normalizeText(text)).length;
}

export function hasText(text: string) {
  return /\P{White_Space}/u.test(text);
}

export function textProblem(t: Translate, format: Formats, text: string) {
  const count = characterCount(text);
  if (count > personalContextLimit)
    return t("web.library.personalContext.textTooLong", {
      count: format.number(count),
      limit: format.number(personalContextLimit),
    });
}

export function removalSentence(
  t: Translate,
  format: Formats,
  { field, kind, count, line }: PersonalContextRemoval,
) {
  return t("web.library.personalContext.removal", {
    field,
    kind,
    count,
    line: format.number(line),
  });
}

import type { CheckPipState } from "@lorebay/ui/check-pips";
import type { CheckState, Tested, TestedOutcome } from "./model";

export const REVIEW_BAR_THRESHOLD = 4;
export const EVIDENCE_LIST_THRESHOLD = 4;
export const EVIDENCE_COLLAPSED_LINES = 3;
export const EVIDENCE_DESKTOP_COLS = 4;
export const EVIDENCE_PHONE_COLS = 2;
export const LONG_HEADLINE_CHARS = 65;
export const LONG_CHECK_TITLE_CHARS = 55;

const STATE_ORDER: Record<CheckState, number> = {
  failed: 0,
  claimed: 1,
  unchecked: 2,
  passed: 3,
};

const BAR_ORDER: Record<CheckPipState, number> = {
  failed: 0,
  passed: 1,
  says: 2,
  unchecked: 3,
  cleared: 3,
  frozen: 3,
  proposed: 3,
};

export function orderReviewChecks(items: readonly Tested[]): Tested[] {
  return [...items].sort((a, b) => STATE_ORDER[a.state] - STATE_ORDER[b.state]);
}

export function reviewBarStates(items: readonly Tested[]): CheckPipState[] {
  return items
    .map((item): CheckPipState =>
      item.state === "claimed" ? "says" : item.state,
    )
    .sort((a, b) => BAR_ORDER[a] - BAR_ORDER[b]);
}

export function isCheckOpen(item: Tested): boolean {
  return item.state !== "passed" && item.state !== "failed";
}

export function nextOpenCheckId(
  ordered: readonly Tested[],
  currentId: string,
  answeredId: string,
): string | undefined {
  const index = ordered.findIndex((item) => item.id === currentId);
  const start = index >= 0 ? index + 1 : 0;
  for (let offset = 0; offset < ordered.length; offset++) {
    const candidate = ordered[(start + offset) % ordered.length];
    if (!candidate || candidate.id === answeredId) continue;
    if (isCheckOpen(candidate)) return candidate.id;
  }
  return undefined;
}

export function isPersonViewer(
  kind: "agent" | "person" | undefined,
  actorId: string | undefined,
  viewerId: string | undefined,
): boolean {
  return kind === "person" && Boolean(viewerId) && actorId === viewerId;
}

export function parseEvidenceList(raw: string | undefined): string[] | null {
  if (!raw) return null;
  let trimmed = raw.trim();
  if (!trimmed || /^https?:\/\//iu.test(trimmed)) return null;
  if (
    (trimmed.startsWith("[") && trimmed.endsWith("]")) ||
    (trimmed.startsWith("(") && trimmed.endsWith(")"))
  ) {
    trimmed = trimmed.slice(1, -1).trim();
  }
  if (!trimmed.includes(",")) return null;
  const parts: string[] = [];
  let current = "";
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i] ?? "";
    if (quote) {
      if (ch === quote) quote = null;
      else current += ch;
      continue;
    }
    if ((ch === '"' || ch === "'") && current.trim().length === 0) {
      quote = ch;
      continue;
    }
    if (ch === ",") {
      parts.push(current.trim());
      current = "";
      continue;
    }
    current += ch;
  }
  if (quote) return null;
  parts.push(current.trim());
  const cleaned = parts.filter(Boolean).map((token) => {
    if (
      token.length >= 2 &&
      ((token.startsWith('"') && token.endsWith('"')) ||
        (token.startsWith("'") && token.endsWith("'")))
    ) {
      return token.slice(1, -1).trim();
    }
    return token;
  });
  if (cleaned.length < EVIDENCE_LIST_THRESHOLD) return null;
  // Reject prose sentences with commas: list values are compact single tokens or short codes.
  const looksLikeProse = cleaned.some(
    (token) =>
      token.length === 0 ||
      token.length > 48 ||
      /\s/u.test(token) ||
      /[.!?]$/u.test(token),
  );
  if (looksLikeProse) return null;
  return cleaned;
}

export interface CheckClaimEntry {
  id: string;
  byName: string;
  harness?: string;
  pass: boolean;
  at?: string;
  note?: string;
  evidence?: string;
  useItemFile?: boolean;
}

export interface SplitCheckOutcomes {
  independent: TestedOutcome[];
  claims: CheckClaimEntry[];
}

export function splitCheckOutcomes(
  item: Tested,
  fallbackAgent: string,
): SplitCheckOutcomes {
  const outcomes = item.outcomes ? [...item.outcomes].reverse() : [];
  const independent = outcomes.filter((entry) => entry.independent);
  const nonIndependent = outcomes.filter((entry) => !entry.independent);
  const claims: CheckClaimEntry[] = nonIndependent.map((entry) => ({
    id: entry.id,
    byName: entry.by.name,
    harness: entry.by.harness,
    pass: entry.pass,
    at: entry.at || undefined,
    note: entry.note,
    evidence: entry.evidence,
  }));
  const hasClaim =
    item.claimedOutcome !== undefined && item.claimedOutcome !== "not_run";
  const claimPass = item.claimedOutcome !== "fail";
  const claimAlreadyShown =
    !item.evidenceFileKey &&
    !item.evidenceTombstone &&
    claims.some(
      (entry) =>
        entry.pass === claimPass &&
        (entry.evidence ?? "") === (item.evidence ?? ""),
    );
  if (hasClaim && (claims.length === 0 || !claimAlreadyShown)) {
    claims.push({
      id: `${item.id}-claim`,
      byName: item.claimedBy ?? fallbackAgent,
      harness: item.claimHarness ?? item.harness,
      pass: item.claimedOutcome !== "fail",
      at:
        independent.length === 0 && claims.length === 0 ? item.when : undefined,
      note:
        independent.length === 0 && claims.length === 0
          ? item.words
          : undefined,
      evidence: item.evidence,
      useItemFile: true,
    });
  } else if (
    claims.length === 0 &&
    independent.length === 0 &&
    item.who &&
    item.state !== "unchecked"
  ) {
    claims.push({
      id: `${item.id}-legacy`,
      byName: item.who,
      harness: item.harness,
      pass: item.state !== "failed",
      at: item.when,
      note: item.words,
      evidence: item.evidence,
      useItemFile: true,
    });
  }
  return { independent, claims };
}

export function withTrailingPeriod(sentence: string): string {
  const trimmed = sentence.trim();
  if (!trimmed || /[.!?]$/u.test(trimmed)) return trimmed;
  return `${trimmed}.`;
}

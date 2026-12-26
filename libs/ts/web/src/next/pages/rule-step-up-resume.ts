"use client";

import {
  clearResumesWhere,
  dropResume,
  resumeMaxAgeMs,
  resumePrefix,
} from "../../shell/resume";

export type RuleStepUpScope = {
  readonly token: string;
  readonly namespaceId: string;
  readonly spaceId: string;
  readonly requestId: string;
};

export type RuleStepUpResumeEntry = RuleStepUpScope & {
  readonly action: "approveRule";
  readonly key: string;
  readonly approveKey: string;
  readonly proposal: string;
  readonly hash: string;
  readonly shown: readonly string[];
  readonly viewerId: string;
  readonly sent: boolean;
  readonly made: number;
};

export type InspectedRuleStepUpResume =
  | { readonly kind: "missing" }
  | { readonly kind: "expired"; readonly entry: RuleStepUpResumeEntry }
  | { readonly kind: "valid"; readonly entry: RuleStepUpResumeEntry };

function isHeldApproval(raw: unknown): raw is RuleStepUpResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Partial<RuleStepUpResumeEntry>;
  return (
    entry.action === "approveRule" &&
    typeof entry.key === "string" &&
    typeof entry.approveKey === "string" &&
    typeof entry.token === "string" &&
    typeof entry.namespaceId === "string" &&
    typeof entry.spaceId === "string" &&
    typeof entry.requestId === "string" &&
    typeof entry.proposal === "string" &&
    typeof entry.hash === "string" &&
    Array.isArray(entry.shown) &&
    entry.shown.every((id) => typeof id === "string") &&
    typeof entry.viewerId === "string" &&
    typeof entry.sent === "boolean" &&
    typeof entry.made === "number" &&
    Number.isFinite(entry.made)
  );
}

export function matchesRuleStepUpScope(
  entry: RuleStepUpResumeEntry,
  scope: RuleStepUpScope,
): boolean {
  return (
    entry.token === scope.token &&
    entry.namespaceId === scope.namespaceId &&
    entry.spaceId === scope.spaceId &&
    entry.requestId === scope.requestId
  );
}

/** Reads an entry without dropping expired ones first, so expiry stays distinct from absence. */
export function inspectRuleStepUpResume(
  key: string,
  nowMs = Date.now(),
): InspectedRuleStepUpResume {
  try {
    const raw = window.sessionStorage.getItem(resumePrefix + key);
    if (!raw) return { kind: "missing" };
    const parsed: unknown = JSON.parse(raw);
    if (!isHeldApproval(parsed) || parsed.key !== key) {
      return { kind: "missing" };
    }
    if (nowMs - parsed.made >= resumeMaxAgeMs) {
      dropResume(key);
      return { kind: "expired", entry: parsed };
    }
    return { kind: "valid", entry: parsed };
  } catch {
    return { kind: "missing" };
  }
}

/** Removes the approvals this tab holds for one request scope, and answers them. */
export function takeRuleStepUpResumes(
  scope: RuleStepUpScope,
): RuleStepUpResumeEntry[] {
  const taken: RuleStepUpResumeEntry[] = [];
  clearResumesWhere((raw) => {
    if (!isHeldApproval(raw) || !matchesRuleStepUpScope(raw, scope)) {
      return false;
    }
    taken.push(raw);
    return true;
  });
  return taken;
}

/** Removes the approvals this tab holds for one link token, and answers them. */
export function takeRuleStepUpResumesByToken(
  token: string,
): RuleStepUpResumeEntry[] {
  const taken: RuleStepUpResumeEntry[] = [];
  clearResumesWhere((raw) => {
    if (!isHeldApproval(raw) || raw.token !== token) return false;
    taken.push(raw);
    return true;
  });
  return taken;
}

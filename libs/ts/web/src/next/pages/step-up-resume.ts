"use client";

import { goalEdits, type GoalEdits } from "../../api/decision-review";
import {
  clearResumesWhere,
  dropResume,
  resumeMaxAgeMs,
  resumePrefix,
} from "../../shell/resume";

export type RuleStepUpScope = {
  readonly token: string;
  readonly namespaceId: string;
  readonly spaceId?: string;
} & (
  | { readonly requestId: string; readonly goalId?: undefined }
  | { readonly requestId?: undefined; readonly goalId: string }
);

export type RuleStepUpResumeEntry = RuleStepUpScope & {
  readonly key: string;
  readonly viewerId: string;
  readonly sent: boolean;
  readonly made: number;
} & (
    | {
        readonly action: "approveRule";
        readonly approveKey: string;
        readonly proposal: string;
        readonly hash: string;
        readonly shown: readonly string[];
      }
    | {
        readonly action: "confirmGoal";
        readonly confirmKey: string;
        readonly goal: string;
        readonly revision: number;
        readonly passes: readonly string[];
      }
    | {
        readonly action: "approveGoalChange";
        readonly approveKey: string;
        readonly goal: string;
        readonly version: number;
        readonly requiresStepUp: boolean;
        readonly edit?: GoalEdits;
        readonly editHash?: string;
      }
    | {
        readonly action: "approveApproval";
        readonly approveKey: string;
        readonly version: number;
        readonly preview?: string;
        readonly stage?: "step_up" | "decision";
      }
  );

export const attemptCard = (entry: RuleStepUpResumeEntry) =>
  entry.action === "approveRule" ? entry.proposal : stepUpScopeId(entry);
export const stepUpScopeId = (scope: RuleStepUpScope) =>
  scope.requestId ?? scope.goalId;
export const attemptShown = (entry: RuleStepUpResumeEntry) =>
  entry.action === "approveRule" ? entry.shown : [];

export type InspectedRuleStepUpResume =
  | { readonly kind: "missing" }
  | { readonly kind: "expired"; readonly entry: RuleStepUpResumeEntry }
  | { readonly kind: "valid"; readonly entry: RuleStepUpResumeEntry };

function isHeldApproval(raw: unknown): raw is RuleStepUpResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Record<string, unknown>;
  const target =
    entry.action === "approveRule"
      ? typeof entry.approveKey === "string" &&
        typeof entry.proposal === "string" &&
        typeof entry.hash === "string" &&
        Array.isArray(entry.shown) &&
        entry.shown.every((id) => typeof id === "string")
      : entry.action === "confirmGoal"
        ? typeof entry.confirmKey === "string" &&
          typeof entry.goal === "string" &&
          typeof entry.revision === "number" &&
          Number.isSafeInteger(entry.revision) &&
          entry.revision > 0 &&
          Array.isArray(entry.passes) &&
          entry.passes.every((key) => typeof key === "string")
        : entry.action === "approveGoalChange"
          ? typeof entry.approveKey === "string" &&
            typeof entry.goal === "string" &&
            typeof entry.version === "number" &&
            Number.isSafeInteger(entry.version) &&
            entry.version > 0 &&
            typeof entry.requiresStepUp === "boolean" &&
            (entry.edit === undefined ||
              goalEdits.safeParse(entry.edit).success) &&
            (entry.editHash === undefined ||
              (typeof entry.editHash === "string" && entry.editHash.length > 0))
          : entry.action === "approveApproval" &&
            typeof entry.approveKey === "string" &&
            typeof entry.version === "number" &&
            Number.isSafeInteger(entry.version) &&
            entry.version > 0 &&
            (entry.preview === undefined ||
              typeof entry.preview === "string") &&
            (entry.stage === undefined ||
              entry.stage === "step_up" ||
              entry.stage === "decision");
  return (
    target &&
    typeof entry.key === "string" &&
    typeof entry.token === "string" &&
    typeof entry.namespaceId === "string" &&
    (entry.spaceId === undefined || typeof entry.spaceId === "string") &&
    ((typeof entry.requestId === "string" && entry.goalId === undefined) ||
      (entry.requestId === undefined &&
        entry.action === "confirmGoal" &&
        typeof entry.goalId === "string" &&
        typeof entry.spaceId === "string" &&
        entry.goalId === entry.goal)) &&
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
    entry.requestId === scope.requestId &&
    entry.goalId === scope.goalId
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

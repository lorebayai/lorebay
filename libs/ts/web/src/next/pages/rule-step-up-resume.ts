"use client";

import { clearResumesWhere, readResume } from "../../shell/resume";

export type RuleStepUpResumeEntry = {
  readonly action: "approveRule";
  readonly key: string;
  readonly approveKey: string;
  readonly token: string;
  readonly proposal: string;
  readonly hash: string;
  readonly viewerId: string;
  readonly made: number;
};

function isHeldApproval(raw: unknown): raw is RuleStepUpResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Partial<RuleStepUpResumeEntry>;
  return (
    entry.action === "approveRule" &&
    typeof entry.key === "string" &&
    typeof entry.approveKey === "string" &&
    typeof entry.token === "string" &&
    typeof entry.proposal === "string" &&
    typeof entry.hash === "string" &&
    typeof entry.viewerId === "string" &&
    typeof entry.made === "number"
  );
}

export function readRuleStepUpResume(
  key: string,
): RuleStepUpResumeEntry | null {
  return readResume(
    key,
    (raw, expected): raw is RuleStepUpResumeEntry =>
      isHeldApproval(raw) && raw.key === expected,
  );
}

/** Removes the approvals this tab holds for one link, and answers them. */
export function takeRuleStepUpResumes(token: string): RuleStepUpResumeEntry[] {
  const taken: RuleStepUpResumeEntry[] = [];
  clearResumesWhere((raw) => {
    if (!isHeldApproval(raw) || raw.token !== token) return false;
    taken.push(raw);
    return true;
  });
  return taken;
}

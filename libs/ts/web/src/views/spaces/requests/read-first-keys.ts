import { readFirstKey } from "@lorebay/ui/read-first";
import type { OwnAgentApproval } from "./own-agent-approval/model";
import type { Request } from "./request";

const WHOLE_DIFF_WORDS = 200;

export function requestReadKey(request: Request): string {
  const id = request.recordId ?? request.id;
  const content =
    request.review?.kind === "knowledge"
      ? request.review.proposals
          .map((item) => `${item.id}:${item.change.hash}`)
          .join("|")
      : request.review?.kind === "result"
        ? request.review.task.result.version
        : (request.submittedVersion ??
          JSON.stringify({
            question: request.question,
            why: request.why,
            meanwhile: request.meanwhile,
            approval: request.approval,
            amount: request.amount,
            payee: request.payee,
            approvalPeriod: request.approvalPeriod,
            askBefore: request.askBefore,
            removed: request.removedKnowledge?.map((item) => [
              item.id,
              item.body,
            ]),
          }));
  return readFirstKey("request", request.target.spaceId, id, content);
}

export function knowledgeChangeReadKey(
  requestId: string,
  change: { id: string; before: string; after: string },
): string {
  return readFirstKey(
    "knowledge-change",
    requestId,
    change.id,
    change.before,
    change.after,
  );
}

export function proposalReadKey(proposal: {
  id: string;
  change: { hash: string };
}): string {
  return readFirstKey("proposal", proposal.id, proposal.change.hash);
}

export function ruleStepUpReadKey(
  spaceId: string,
  requestId: string,
  change: { id: string; proposal: { id: string; change: { hash: string } } },
): string {
  return readFirstKey(
    "rule-step-up",
    spaceId,
    requestId,
    change.id,
    change.proposal.id,
    change.proposal.change.hash,
  );
}

export function ownAgentReadKey(approval: OwnAgentApproval): string {
  return readFirstKey(
    "own-agent",
    approval.id,
    approval.title,
    JSON.stringify(approval.facts.map(({ label, value }) => [label, value])),
  );
}

export function resultReadKey(
  spaceId: string,
  taskId: string,
  version: number,
): string {
  return readFirstKey("result", spaceId, taskId, version);
}

export function personalProposalReadKey(
  revision: string,
  proposalId: string,
  text: string,
): string {
  return readFirstKey("personal-context", revision, proposalId, text);
}

function wordCount(text: string): number {
  const trimmed = text.trim();
  return trimmed ? trimmed.split(/\s+/u).length : 0;
}

/** Rules and large edits (over 200 words) open with full context. */
export function opensWhole(
  before: string,
  after: string,
  rule?: boolean,
): boolean {
  if (rule) return true;
  if (before === after) return false;
  const delta = Math.abs(wordCount(after) - wordCount(before));
  return delta > WHOLE_DIFF_WORDS || wordCount(after) > WHOLE_DIFF_WORDS;
}

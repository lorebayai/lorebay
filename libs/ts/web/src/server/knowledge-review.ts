import "server-only";

import {
  getKnowledgeRequest,
  listKnowledgeRequests,
  readKnowledge,
  type KnowledgeDeclineReason,
  type KnowledgeEntry,
  type KnowledgeProposalItem,
  type SpaceRequest,
  type SpaceRequestDetail,
} from "../api/knowledge";
import { noticeDate } from "../tables/notice-change";
import { initials } from "../views/people/members/model";
import {
  levelsAt,
  type Folder,
  type Waiting,
} from "../views/spaces/knowledge/library/model";
import type {
  Decision,
  Decisions,
  ReviewChange,
  ReviewProposal,
} from "../views/spaces/knowledge/review/review-model";
import { ageText } from "../views/spaces/requests/request";
import { call, WebApiError } from "./caller";
import {
  collectPages,
  deriveFolderName,
  mergeEntry,
  projectEntry,
} from "./knowledge";

export interface ProposalChangeBinding {
  proposalUuid: string;
  hash: string;
  requestId: string;
  entryPath: string;
}

export interface KnowledgeReviewData {
  root: Folder;
  proposals: readonly ReviewProposal[];
  decisions: Decisions;
  otherWaits: readonly number[];
  waiting?: Waiting;
  hiddenRules: number;
  bindings: Readonly<Record<string, ProposalChangeBinding>>;
}

const declineLabels: Record<KnowledgeDeclineReason, string> = {
  duplicate: "Duplicate",
  not_needed: "Not needed",
  not_true: "Not true",
  wrong_place: "Wrong place",
};

const hasOp = (ops: readonly { operation: string }[], ...names: string[]) =>
  ops.some((d) => names.includes(d.operation));

const canApproveProposal = (p: KnowledgeProposalItem) =>
  hasOp(p.decisions, "approve", "approve_knowledge");

const canDeclineProposal = (p: KnowledgeProposalItem) =>
  hasOp(p.decisions, "decline", "decline_knowledge");

const parentSegments = (path: string | null | undefined) =>
  path ? path.split("/").filter(Boolean).slice(0, -1) : [];

const entryRefOf = (item: KnowledgeProposalItem) =>
  item.target.id || item.base_path || item.target.path;

const baseKeyOf = (item: KnowledgeProposalItem) =>
  `${entryRefOf(item)}:${String(item.base_version ?? "")}`;

function ageAndHours(createdAt: string, nowMs: number) {
  const minutes = Math.max(
    0,
    Math.floor((nowMs - Date.parse(createdAt)) / 60_000),
  );
  return {
    age: ageText(minutes),
    hours: Math.max(1, Math.floor(minutes / 60)),
  };
}

function changeKindOf(item: KnowledgeProposalItem): ReviewChange["kind"] {
  if (item.action === "create") return "new";
  if (item.action === "delete") return "remove";
  if (item.rule_change && item.new_rule) return "rule";
  const from = parentSegments(item.base_path ?? item.target.path).join("/");
  if (item.new_path && parentSegments(item.new_path).join("/") !== from)
    return "move";
  if (item.new_name && item.base_name && item.new_name !== item.base_name)
    return "rename";
  return "edit";
}

function declineReasonText(item: KnowledgeProposalItem): string | undefined {
  const label = item.decline_reason
    ? item.decline_reason === "duplicate" && item.decline_duplicate_of
      ? `Duplicate of ${item.decline_duplicate_of.path || item.decline_duplicate_of.key}`
      : declineLabels[item.decline_reason]
    : undefined;
  const note = item.reject_reason?.trim();
  return (
    [label, note && note !== label ? note : undefined]
      .filter(Boolean)
      .join(" · ") || undefined
  );
}

function folderLabel(root: Folder, segments: readonly string[]): string {
  const names = levelsAt(root, segments)
    .slice(1)
    .map((f) => f.name);
  return names.length > 0
    ? names.join(" / ")
    : segments.map(deriveFolderName).join(" / ") || "Knowledge";
}

function mapDecision(
  item: KnowledgeProposalItem,
  req: SpaceRequestDetail,
  timeZone: string,
): Decision | undefined {
  if (item.status === "pending" || item.status === "stale") return undefined;
  const kind: Decision["kind"] =
    item.status === "approved" || item.status === "resolved"
      ? "approved"
      : "declined";
  const actor = item.decided_by ?? req.decided_by ?? undefined;
  const at = item.decided_at ?? req.decided_at ?? undefined;
  return {
    kind,
    revision: String(item.revision),
    ...(kind === "declined" ? { reason: declineReasonText(item) } : {}),
    ...(actor && at
      ? {
          recordedBy: {
            reviewer: {
              kind: "person",
              name: actor,
              initials: initials(actor),
            },
            at: noticeDate(at, timeZone),
          },
        }
      : {}),
  };
}

function proposalTitle(req: SpaceRequest): string {
  if (req.proposals.length > 1)
    return `${String(req.proposals.length)} proposed changes`;
  const first = req.proposals[0];
  return (
    req.target?.title ??
    first?.new_name ??
    first?.base_name ??
    req.key ??
    "Review changes"
  );
}

async function safeGet<T>(fn: () => Promise<T>): Promise<T | undefined> {
  try {
    return await fn();
  } catch (error) {
    if (error instanceof WebApiError && error.code === "not_found.generic")
      return undefined;
    throw error;
  }
}

const isKnowledgeRequest = (row: {
  kind: string;
  proposals: readonly unknown[];
}) => row.kind === "knowledge" || row.proposals.length > 0;

export async function readKnowledgeReviewData({
  namespace,
  space,
  root,
  timeZone,
  viewerPersonId,
  focusRequestKey,
  includeAllOpen,
}: {
  namespace: string;
  space: string;
  root: Folder;
  timeZone: string;
  viewerPersonId?: string;
  focusRequestKey?: string;
  includeAllOpen: boolean;
}): Promise<KnowledgeReviewData> {
  const pending = await collectPages((cursor) =>
    call(listKnowledgeRequests, {
      namespace,
      space,
      status: "pending",
      limit: 100,
      cursor,
    }),
  );
  const nowMs = Date.now();
  const proposalRows = pending.filter(isKnowledgeRequest);
  const waitingRow = proposalRows.find(
    (req) =>
      (viewerPersonId && req.waits_on?.id === viewerPersonId) ||
      req.proposals.some(canApproveProposal),
  );
  const waiting: Waiting | undefined = waitingRow && {
    title: proposalTitle(waitingRow),
    age: ageAndHours(waitingRow.created_at, nowMs).age,
    actor: waitingRow.requester_agent_name ?? waitingRow.requested_by,
    harness: "",
  };
  const hiddenRules = proposalRows.filter((req) =>
    req.proposals.some((p) => p.rule_change && !canApproveProposal(p)),
  ).length;
  const otherWaits = pending
    .filter(
      (row) =>
        !isKnowledgeRequest(row) ||
        !(
          hasOp(row.decisions, "approve", "approve_knowledge") ||
          row.proposals.some(
            (p) => canApproveProposal(p) || canDeclineProposal(p),
          )
        ),
    )
    .map((row) => ageAndHours(row.created_at, nowMs).hours);

  const keys = new Set<string>(
    includeAllOpen ? proposalRows.map((r) => r.key ?? r.id) : [],
  );
  if (focusRequestKey) keys.add(focusRequestKey);

  const detailed = (
    await Promise.all(
      [...keys].map((request) =>
        safeGet(async () => {
          const detail = await call(getKnowledgeRequest, {
            namespace,
            space,
            request,
          });
          return isKnowledgeRequest(detail) ? detail : undefined;
        }),
      ),
    )
  ).filter((item): item is SpaceRequestDetail => item !== undefined);

  const baseReads = new Map<string, KnowledgeEntry | undefined>();
  await Promise.all(
    detailed.flatMap((req) =>
      req.proposals.map(async (p) => {
        const entry = entryRefOf(p);
        const key = baseKeyOf(p);
        if (baseReads.has(key)) return;
        baseReads.set(
          key,
          p.action === "create" || !entry
            ? undefined
            : await safeGet(() =>
                call(readKnowledge, {
                  namespace,
                  space,
                  entry,
                  ...(p.base_version ? { r: p.base_version } : {}),
                }),
              ),
        );
      }),
    ),
  );

  let nextRoot = root;
  const decisions: Record<string, Decision> = {};
  const bindings: Record<string, ProposalChangeBinding> = {};
  const proposals: ReviewProposal[] = detailed.map((req) => {
    const requestKey = req.key ?? req.id;
    const { age, hours } = ageAndHours(req.created_at, nowMs);
    const canApprove =
      hasOp(req.decisions, "approve", "approve_knowledge") ||
      req.proposals.some(canApproveProposal);
    const canDeclineOwn =
      hasOp(req.decisions, "decline", "decline_knowledge") ||
      req.proposals.some(canDeclineProposal);
    const allDecided = req.proposals.every(
      (p) => p.status !== "pending" && p.status !== "stale",
    );
    const condition: ReviewProposal["condition"] =
      !allDecided && !canApprove
        ? canDeclineOwn
          ? "own-party"
          : "viewer"
        : req.proposals.some((p) => p.revised_at)
          ? "revised"
          : undefined;
    const first = req.proposals[0];
    const changes: ReviewChange[] = req.proposals.map((item) => {
      const baseEntry = baseReads.get(baseKeyOf(item));
      if (baseEntry)
        nextRoot = mergeEntry(nextRoot, projectEntry(baseEntry, timeZone)).root;
      const kind = changeKindOf(item);
      const targetSegments = parentSegments(
        item.new_path ?? item.base_path ?? item.target.path,
      );
      const placementFolder = folderLabel(nextRoot, targetSegments);
      const decision = mapDecision(item, req, timeZone);
      if (decision) decisions[item.id] = decision;
      bindings[item.id] = {
        proposalUuid: item.id,
        hash: item.hash,
        requestId: requestKey,
        entryPath: item.target.path || (item.new_path ?? ""),
      };
      return {
        id: item.id,
        title: item.new_name ?? item.base_name ?? item.target.title,
        entryId: item.target.id || item.target.key || item.target.path,
        kind,
        ...(item.new_name ? { name: item.new_name } : {}),
        ...(item.new_summary ? { summary: item.new_summary } : {}),
        before: item.action === "create" ? "" : (baseEntry?.content ?? ""),
        after:
          item.action === "delete"
            ? ""
            : (item.new_content ?? baseEntry?.content ?? item.new_name ?? ""),
        placement:
          kind === "move" ? `Moves to ${placementFolder}.` : placementFolder,
        effects: [],
        ...(kind === "move"
          ? {
              destinationPath: targetSegments,
              destinationFolder: placementFolder,
            }
          : {}),
        ...(item.status === "stale"
          ? {
              stale: true,
              ...(item.base_version
                ? { staleRevision: String(item.base_version) }
                : {}),
            }
          : {}),
        revision: String(item.revision),
      };
    });

    return {
      id: requestKey,
      title: proposalTitle(req),
      folder:
        parentSegments(
          first?.base_path ?? first?.new_path ?? first?.target.path,
        ).at(0) ?? "knowledge",
      age,
      hours,
      agent: req.requester_agent_name ?? req.requested_by,
      harness: "",
      sponsor: req.requested_by,
      rationale: first?.rationale ?? first?.new_summary ?? "",
      group:
        viewerPersonId && req.waits_on?.id === viewerPersonId
          ? "you"
          : canApprove
            ? "also"
            : "agents",
      changes,
      ...(condition ? { condition } : {}),
    };
  });

  return {
    root: nextRoot,
    proposals,
    decisions,
    otherWaits,
    waiting,
    hiddenRules,
    bindings,
  };
}

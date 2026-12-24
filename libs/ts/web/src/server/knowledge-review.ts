import { getLocale, getTranslations } from "next-intl/server";
import { agentNameForReader } from "@lorebay/ui/agent-name";
import type { Translate } from "@lorebay/ui/messages";
import "server-only";

import {
  getKnowledgeRequest,
  listKnowledgeRequests,
  listKnowledgeRules,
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
  deriveFolderName,
  folderPathLabel,
  type Folder,
  type Waiting,
} from "../views/spaces/knowledge/library/model";
import type {
  Decision,
  Decisions,
  ProposalWithdrawal,
  ReviewChange,
  ReviewProposal,
  RuleLimit,
} from "../views/spaces/knowledge/review/review-model";
import { ageText } from "../views/spaces/requests/request";
import { call, WebApiError } from "./caller";
import { collectPages, mergeEntry, projectEntry } from "./knowledge";
import {
  mayReadPending,
  ownChangeRights,
  type SpaceStanding,
} from "./knowledge-own-change";

export interface ProposalChangeBinding {
  proposalUuid: string;
  hash: string;
  dismissal: "decline" | "dismiss";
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
  focusedKey?: string;
  focusedRequestId?: string;
  /** Pending changes from the reader or their agents. */
  own?: { waiting: number; redo: number };
  /** Request IDs by review row, for the rows that wait on the viewer. */
  waitingOnViewer: Readonly<Record<string, string>>;
  ruleLimit?: RuleLimit;
}

// Core's Rules limit in characters; its usage answer is a whole percent of it.
const rulesLimitCharacters = 10_000;

const declineLabels: Record<KnowledgeDeclineReason, string> = {
  duplicate: "Duplicate",
  not_needed: "Not needed",
  not_true: "Not true",
  wrong_place: "Wrong place",
};

const hasOp = (ops: readonly { operation: string }[], ...names: string[]) =>
  ops.some((d) => names.includes(d.operation));

const canApproveProposal = (p: KnowledgeProposalItem) =>
  hasOp(p.decisions, "approve_knowledge");

const canDeclineProposal = (p: KnowledgeProposalItem) =>
  hasOp(p.decisions, "decline_knowledge", "dismiss_knowledge");

const canApproveRequest = (req: SpaceRequest) =>
  hasOp(req.decisions, "approve_knowledge") ||
  req.proposals.some(canApproveProposal);

const hidesRule = (req: SpaceRequest) =>
  req.proposals.some(
    (p) =>
      p.status === "pending" &&
      (p.rule_change || p.new_rule === true) &&
      !canApproveProposal(p) &&
      !canDeclineProposal(p),
  );

const harnessOf = (req: SpaceRequest) =>
  req.asker.kind === "agent" ? req.asker.vendor?.name : undefined;

function whoseChange(
  req: SpaceRequest,
  viewerPersonId: string | undefined,
): ReviewProposal["mine"] {
  // Only the way back proposed after "Not me" carries a note; it is nobody's own.
  if (!viewerPersonId || req.words?.note) return undefined;
  if (req.asker.kind === "agent")
    return req.asker.sponsor === viewerPersonId ? "agent" : undefined;
  return req.asker.id === viewerPersonId ? "person" : undefined;
}

/** The reader's group in Review, which the bar over the library follows. */
function readerGroup(
  req: SpaceRequest,
  viewerPersonId: string | undefined,
): ReviewProposal["group"] {
  if (whoseChange(req, viewerPersonId)) return "agents";
  // An out-of-date change waits on nobody.
  const pending = req.proposals.filter((p) => p.status === "pending");
  if (pending.length > 0 && pending.every((p) => p.outdated)) return "also";
  return viewerPersonId && req.waits_on?.id === viewerPersonId ? "you" : "also";
}

const parentSegments = (path: string | null | undefined) =>
  path ? path.split("/").filter(Boolean).slice(0, -1) : [];

const leafOf = (path: string | null | undefined) =>
  path?.split("/").filter(Boolean).at(-1) ?? "";

// Core derives an entry's name from its path's last segment when no name is set.
const derivedNameOf = (path: string | null | undefined) =>
  deriveFolderName(leafOf(path));

function namesOf(item: KnowledgeProposalItem, baseEntry?: KnowledgeEntry) {
  const basePath = item.base_path ?? item.target.path;
  const baseName = item.base_name ?? baseEntry?.name ?? item.target.title;
  const proposedPath = item.new_path ?? basePath;
  // Approval derives the name from the proposed path when the name is cleared, or was never set and the path's last segment changes.
  const nameFollowsPath =
    item.clear_name === true ||
    (!item.new_name && proposedPath !== basePath && !item.base_name_explicit);
  const newName =
    item.new_name ?? (nameFollowsPath ? derivedNameOf(proposedPath) : baseName);
  return { basePath, baseName, proposedPath, newName };
}

const entryRefOf = (item: KnowledgeProposalItem) =>
  item.target.id || item.base_path || item.target.path;

const baseKeyOf = (item: KnowledgeProposalItem) =>
  `${entryRefOf(item)}:${String(item.base_version ?? "")}`;

function ageAndHours(t: Translate, createdAt: string, nowMs: number) {
  const minutes = Math.max(
    0,
    Math.floor((nowMs - Date.parse(createdAt)) / 60_000),
  );
  return {
    age: ageText(t, minutes),
    hours: minutes / 60,
  };
}

function changeKindOf(
  item: KnowledgeProposalItem,
  bodyChanged: boolean,
  renamed: boolean,
  moved: boolean,
): ReviewChange["kind"] {
  if (item.action === "create") return "new";
  if (item.action === "delete") return "remove";
  if (item.rule_change && item.new_rule) return "rule";
  if (moved) return "move";
  if (!bodyChanged && renamed) return "rename";
  return "edit";
}

function proposedRuleFlag(
  item: KnowledgeProposalItem,
  existingIsRule: boolean,
): boolean | undefined {
  if (item.new_rule === true) return true;
  if (item.new_rule === false) {
    return item.rule_change || existingIsRule ? false : undefined;
  }
  return item.rule_change || existingIsRule ? true : undefined;
}

function declineReasonText(item: KnowledgeProposalItem): string | undefined {
  const formatted = item.reject_reason?.trim();
  if (formatted) return formatted;
  if (!item.decline_reason) return undefined;
  return item.decline_reason === "duplicate" && item.decline_duplicate_of
    ? `Duplicate of ${item.decline_duplicate_of.path || item.decline_duplicate_of.key}`
    : declineLabels[item.decline_reason];
}

function mapDecision(
  locale: string,
  item: KnowledgeProposalItem,
  req: SpaceRequestDetail,
  timeZone: string,
): Decision | undefined {
  if (
    item.status === "pending" ||
    item.status === "stale" ||
    item.status === "withdrawn"
  )
    return undefined;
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
            at: noticeDate(locale, at, timeZone),
          },
        }
      : {}),
  };
}

function sameDayInZone(iso: string, timeZone: string, nowMs: number): boolean {
  const format = new Intl.DateTimeFormat("en-CA", { timeZone });
  return format.format(new Date(iso)) === format.format(new Date(nowMs));
}

function withdrawalClock(iso: string, timeZone: string): string {
  return new Intl.DateTimeFormat("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  }).format(new Date(iso));
}

function sentenceCase(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return "";
  const capped = trimmed.charAt(0).toUpperCase() + trimmed.slice(1);
  return /[.!?]$/.test(capped) ? capped : `${capped}.`;
}

function withdrawalCause(req: SpaceRequestDetail): string | undefined {
  const reason = req.reason?.trim();
  if (reason) return sentenceCase(reason);
  if (!req.cause) return undefined;
  if (req.cause === "task_ended") {
    const taskKey = req.task?.key ?? req.from_task_key;
    return sentenceCase(taskKey ? `${taskKey} ended` : "Task ended");
  }
  return sentenceCase(req.cause.replaceAll("_", " "));
}

function mapWithdrawal(
  locale: string,
  req: SpaceRequestDetail,
  timeZone: string,
  nowMs: number,
  item?: KnowledgeProposalItem,
): ProposalWithdrawal {
  const cause = withdrawalCause(req);
  const agent =
    item?.requester_agent_name ?? req.requester_agent_name ?? undefined;
  const requester = item?.requested_by ?? req.requested_by;
  const rawActor = item?.decided_by ?? req.decided_by ?? undefined;
  const at = item?.decided_at ?? req.decided_at ?? undefined;
  // Manual withdrawals store the sponsor's person_id in decided_by even when the agent called withdraw_request; match Core's actor naming.
  const by = cause ? (rawActor ?? "Lorebay") : (agent ?? rawActor ?? requester);
  const clock = at ? withdrawalClock(at, timeZone) : undefined;
  const date =
    at && !sameDayInZone(at, timeZone, nowMs)
      ? noticeDate(locale, at, timeZone, nowMs)
      : undefined;
  const wholeRequest = !item || req.proposals.length <= 1;
  return {
    ...(cause ? { cause, ...(agent ? { told: agent } : {}) } : {}),
    ...(by ? { by } : {}),
    ...(wholeRequest && req.key ? { requestKey: req.key } : {}),
    ...(clock ? { clock } : {}),
    ...(date ? { date } : {}),
    ...(at ? { isoDate: at } : {}),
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

function waitingBar(
  t: Translate,
  rows: readonly SpaceRequest[],
  viewerPersonId: string | undefined,
  nowMs: number,
): Waiting | undefined {
  const open = rows
    .map((req) => ({
      req,
      group: readerGroup(req, viewerPersonId),
      left: req.proposals.filter(
        (p) => p.status === "pending" && !p.outdated && canApproveProposal(p),
      ),
    }))
    .filter(({ left }) => left.length);
  const mine = open.filter(({ group }) => group === "you");
  const group = mine.length ? "you" : "also";
  const shown = mine.length ? mine : open.filter((row) => row.group === "also");
  const [first] = shown;
  if (!first) return undefined;
  const { req } = first;
  const count = shown.reduce((sum, { left }) => sum + left.length, 0);
  const oldest = shown
    .map((row) => row.req.created_at)
    .reduce((a, b) => (Date.parse(a) <= Date.parse(b) ? a : b));
  const oneAsker = shown.every((row) => row.req.asker.id === req.asker.id);
  const onePerson = shown.every(
    (row) => row.req.waits_on?.id === req.waits_on?.id,
  );
  const [last] = first.left;
  return {
    group,
    count,
    age: ageAndHours(t, oldest, nowMs).age,
    ...(count === 1 && last
      ? {
          entry:
            req.proposals.length > 1
              ? namesOf(last).newName
              : proposalTitle(req),
        }
      : {}),
    ...(oneAsker
      ? {
          actor:
            req.requester_agent_name && req.asker.kind === "agent"
              ? agentNameForReader(
                  t,
                  req.requester_agent_name,
                  { id: req.asker.sponsor, name: req.requested_by },
                  viewerPersonId ? { id: viewerPersonId } : undefined,
                )
              : (req.requester_agent_name ?? req.requested_by),
          agent: Boolean(req.requester_agent_name),
          harness: harnessOf(req),
        }
      : {}),
    ...(group === "also" && onePerson && req.waits_on
      ? { waitsOn: req.waits_on.name }
      : {}),
  };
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
}) => row.kind === "proposal" || row.proposals.length > 0;

async function readPendingChanges(namespace: string, space: string) {
  const pending = await collectPages((cursor) =>
    call(listKnowledgeRequests, {
      namespace,
      space,
      status: "pending",
      limit: 100,
      cursor,
    }),
  );
  return pending.filter(isKnowledgeRequest);
}

/** Where an entry's waiting line leads this reader; `request` is set when there is one. */
export async function readWayToChange({
  namespace,
  space,
  entryId,
  viewerPersonId,
  opensRequest,
}: {
  namespace: string;
  space: string;
  entryId: string;
  viewerPersonId?: string;
  /** Whether an entry's address can open one request. */
  opensRequest: boolean;
}) {
  const here = (p: KnowledgeProposalItem) =>
    p.status === "pending" && p.target.id === entryId;
  const open = (await readPendingChanges(namespace, space)).filter((row) =>
    row.proposals.some(here),
  );
  const approvable = open.filter((row) =>
    row.proposals.some((p) => here(p) && !p.outdated && canApproveProposal(p)),
  );
  const shown = approvable.length
    ? approvable
    : open.filter((row) => whoseChange(row, viewerPersonId));
  const [first] = shown;
  if (!first) return undefined;
  return {
    entryId,
    approves: approvable.length > 0,
    ...(opensRequest && shown.length === 1
      ? { request: first.key ?? first.id }
      : {}),
  };
}

const changesRule = (item: KnowledgeProposalItem) =>
  item.rule_change === true || item.new_rule != null;

/** `req` with only the pending changes this reader's list holds. */
function readableRequest<T extends SpaceRequest>(
  req: T,
  standing: SpaceStanding,
  viewerPersonId: string | undefined,
): T | undefined {
  const mine = whoseChange(req, viewerPersonId);
  const proposals = req.proposals.filter(
    (p) =>
      (p.status !== "pending" && p.status !== "stale") ||
      mayReadPending(standing, { mine, rule: changesRule(p) }),
  );
  if (req.proposals.length && !proposals.length) return undefined;
  return { ...req, proposals };
}

function ownOpen(
  rows: readonly SpaceRequest[],
  viewerPersonId: string | undefined,
) {
  const open = rows
    .filter((row) => whoseChange(row, viewerPersonId))
    .flatMap((row) => row.proposals.filter((p) => p.status === "pending"));
  if (!open.length) return undefined;
  const redo = open.filter((p) => p.outdated).length;
  return { waiting: open.length - redo, redo };
}

export async function readKnowledgeReviewData({
  namespace,
  space,
  root,
  timeZone,
  standing,
  viewerPersonId,
  focusRequestKey,
  includeAllOpen,
}: {
  namespace: string;
  space: string;
  root: Folder;
  timeZone: string;
  standing: SpaceStanding;
  viewerPersonId?: string;
  focusRequestKey?: string;
  includeAllOpen: boolean;
}): Promise<KnowledgeReviewData> {
  const [t, locale] = await Promise.all([getTranslations(), getLocale()]);
  const proposalRows = await readPendingChanges(namespace, space);
  const nowMs = Date.now();
  const waiting = waitingBar(t, proposalRows, viewerPersonId, nowMs);
  const theirs = proposalRows.filter(
    (row) => !whoseChange(row, viewerPersonId),
  );
  const hiddenRules = theirs.filter(hidesRule).length;
  const otherWaits = theirs
    .filter(
      (row) =>
        !hidesRule(row) &&
        !(
          canApproveRequest(row) ||
          row.proposals.some((p) => canDeclineProposal(p))
        ),
    )
    .map((row) => ageAndHours(t, row.created_at, nowMs).hours);

  const readDetail = (request: string) =>
    safeGet(async () => {
      const detail = await call(getKnowledgeRequest, {
        namespace,
        space,
        request,
      });
      return isKnowledgeRequest(detail) ? detail : undefined;
    });
  const focusLower = focusRequestKey?.toLowerCase();
  const isFocus = (row: SpaceRequest) =>
    (row.key ?? row.id).toLowerCase() === focusLower;
  // A change opened by its address is whole for everyone in the space; the list is not.
  const [focus, ...others] = await Promise.all([
    focusRequestKey ? readDetail(focusRequestKey) : undefined,
    ...(includeAllOpen
      ? proposalRows
          .filter(
            (row) =>
              !isFocus(row) && readableRequest(row, standing, viewerPersonId),
          )
          .map(async (row) => {
            const detail = await readDetail(row.key ?? row.id);
            return detail && readableRequest(detail, standing, viewerPersonId);
          })
      : []),
  ]);
  const seen = new Set<string>();
  const detailed = [...others, focus].filter(
    (item): item is SpaceRequestDetail => {
      if (!item) return false;
      const key = item.key ?? item.id;
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    },
  );
  const focusedKey = focus ? (focus.key ?? focus.id) : undefined;

  const entryReads = new Map<string, Promise<KnowledgeEntry | undefined>>();
  const readEntry = (entry: string, r?: number) => {
    const key = `${entry}:${String(r ?? "")}`;
    let read = entryReads.get(key);
    if (!read) {
      read = safeGet(() =>
        call(readKnowledge, { namespace, space, entry, ...(r ? { r } : {}) }),
      );
      entryReads.set(key, read);
    }
    return read;
  };

  const liveEntries = new Map<string, KnowledgeEntry>();
  const baseEntries = new Map<string, KnowledgeEntry | undefined>();
  await Promise.all(
    detailed.flatMap((req) =>
      req.proposals.map(async (p) => {
        const entry = entryRefOf(p);
        if (p.action === "create" || !entry) return;
        const live = await readEntry(entry);
        if (live) liveEntries.set(entry, live);
        baseEntries.set(
          baseKeyOf(p),
          p.base_version && live?.version !== p.base_version
            ? await readEntry(entry, p.base_version)
            : live,
        );
      }),
    ),
  );

  const needsRuleLimit = detailed.some(
    (req) =>
      canApproveRequest(req) &&
      req.proposals.some(
        (p) =>
          p.rule_change ||
          p.new_rule === true ||
          baseEntries.get(baseKeyOf(p))?.rule ||
          liveEntries.get(entryRefOf(p))?.rule,
      ),
  );
  const ruleLimit: RuleLimit | undefined = needsRuleLimit
    ? await call(listKnowledgeRules, { namespace, space, limit: 1 }).then(
        ({ usage }) => ({
          share: usage.share,
          max: rulesLimitCharacters,
        }),
      )
    : undefined;

  let nextRoot = root;
  for (const live of liveEntries.values()) {
    nextRoot = mergeEntry(nextRoot, projectEntry(locale, live, timeZone)).root;
  }
  const decisions: Record<string, Decision> = {};
  const bindings: Record<string, ProposalChangeBinding> = {};
  const proposals: ReviewProposal[] = detailed.map((req) => {
    const requestKey = req.key ?? req.id;
    const { age, hours } = ageAndHours(t, req.created_at, nowMs);
    const canApprove = canApproveRequest(req);
    const canDeclineOwn =
      hasOp(req.decisions, "decline_knowledge", "dismiss_knowledge") ||
      req.proposals.some(canDeclineProposal);
    const allDecided = req.proposals.every(
      (p) => p.status !== "pending" && p.status !== "stale",
    );
    const withdrawn =
      req.status === "withdrawn" ||
      (req.proposals.length > 0 &&
        req.proposals.every((p) => p.status === "withdrawn"));
    const withdrawal = withdrawn
      ? mapWithdrawal(locale, req, timeZone, nowMs)
      : undefined;
    const mine = whoseChange(req, viewerPersonId);
    const condition: ReviewProposal["condition"] = withdrawn
      ? "decided"
      : req.proposals.some((p) => hasOp(p.decisions, "dismiss_knowledge"))
        ? "reversing"
        : !allDecided && !canApprove
          ? mine || canDeclineOwn
            ? "own-party"
            : "viewer"
          : undefined;
    const first = req.proposals[0];
    const rights = (item: KnowledgeProposalItem) =>
      ownChangeRights(standing, {
        mine,
        open: item.status === "pending",
        approves: canApproveProposal(item),
      });
    const changes: ReviewChange[] = req.proposals.map((item) => {
      const baseEntry = baseEntries.get(baseKeyOf(item));
      const baseContent = baseEntry?.content ?? "";
      const bodyChanged =
        item.new_content !== undefined && item.new_content !== baseContent;
      const { basePath, baseName, proposedPath, newName } = namesOf(
        item,
        baseEntry,
      );
      const renamed = newName !== baseName;
      const fromSegments = parentSegments(basePath);
      const targetSegments = parentSegments(proposedPath);
      const moved = fromSegments.join("/") !== targetSegments.join("/");
      const kind = changeKindOf(item, bodyChanged, renamed, moved);
      const baseLeaf = leafOf(basePath);
      const newLeaf = leafOf(proposedPath);
      const leafChanged = newLeaf !== baseLeaf;
      const moves = kind === "move" || (kind === "rule" && moved);
      const placementFolder = folderPathLabel(nextRoot, targetSegments);
      const folderName = targetSegments.length
        ? placementFolder
        : t("web.knowledge.topLevel");
      const decision = mapDecision(locale, item, req, timeZone);
      if (decision) decisions[item.id] = decision;
      bindings[item.id] = {
        proposalUuid: item.id,
        hash: item.hash,
        dismissal: hasOp(item.decisions, "dismiss_knowledge")
          ? "dismiss"
          : "decline",
        requestId: req.id,
        entryPath: item.target.path || (item.new_path ?? ""),
      };
      let before: string;
      let after: string;
      if (item.action === "create") {
        before = "";
        after = item.new_content ?? item.new_name ?? "";
      } else if (item.action === "delete") {
        before = baseContent;
        after = "";
      } else if (!bodyChanged && kind === "rename") {
        before = baseName;
        after = newName;
      } else if (!bodyChanged && kind === "move") {
        before = `${folderPathLabel(nextRoot, fromSegments)} / ${leafChanged ? baseLeaf : baseName}`;
        after = `${placementFolder} / ${leafChanged ? newLeaf : newName}`;
      } else {
        before = baseContent;
        after = item.new_content ?? baseContent;
      }
      const existingIsRule = Boolean(
        baseEntry?.rule || liveEntries.get(entryRefOf(item))?.rule,
      );
      const proposedRule = proposedRuleFlag(item, existingIsRule);
      const baseSummary =
        item.action === "create" ? "" : (baseEntry?.summary ?? "");
      const summary = item.new_summary ?? undefined;
      return {
        id: item.id,
        title: newName,
        entryId: item.target.id || item.target.key || item.target.path,
        kind,
        ...(item.new_name || renamed ? { name: newName } : {}),
        ...(summary !== undefined
          ? { summary, summaryBefore: baseSummary }
          : {}),
        ...(proposedRule !== undefined ? { rule: proposedRule } : {}),
        ...(existingIsRule && item.action !== "create"
          ? { ruleBefore: true }
          : {}),
        ...(renamed && item.action !== "create"
          ? { nameBefore: baseName }
          : {}),
        ...(leafChanged && item.action === "change"
          ? { address: proposedPath }
          : {}),
        before,
        after,
        ...(!bodyChanged && (kind === "move" || kind === "rename")
          ? { textUnchanged: true }
          : {}),
        ...(item.target.key ? { key: item.target.key } : {}),
        ...(item.target.path ? { path: item.target.path } : {}),
        ...(item.base_version ? { writtenFor: item.base_version } : {}),
        ...(item.action !== "delete" && item.new_content !== undefined
          ? { body: item.new_content }
          : {}),
        folderPath: targetSegments,
        placement: moves
          ? `Moves to ${folderName}${leafChanged ? ` / ${newLeaf}` : ""}.`
          : folderName,
        effects: [],
        ...(item.action === "create" ? { destinationFolder: folderName } : {}),
        ...(moves
          ? {
              destinationPath: targetSegments,
              destinationFolder: folderName,
            }
          : {}),
        ...(leafChanged && item.action === "change"
          ? { destinationSlug: newLeaf }
          : {}),
        ...(item.status === "stale"
          ? { stale: true, staleReason: "removed" as const }
          : item.outdated === true
            ? {
                stale: true,
                ...(item.base_version
                  ? { staleRevision: String(item.base_version) }
                  : {}),
              }
            : {}),
        ...(!withdrawn && item.status === "withdrawn"
          ? { withdrawn: mapWithdrawal(locale, req, timeZone, nowMs, item) }
          : {}),
        revision: String(item.revision),
        ...(rights(item).mayTakeBack ? { mayTakeBack: true } : {}),
        // A Rule change takes a step-up, and this server offers none.
        ...(item.rule_change ? { unapprovable: true } : {}),
        ...(item.status === "pending" && !canApproveProposal(item)
          ? { noApproveDecision: true }
          : {}),
        ...(item.status === "pending" && !canDeclineProposal(item)
          ? { noDeclineDecision: true }
          : {}),
      };
    });
    const person = req.requester_agent_name
      ? undefined
      : { name: req.requested_by, initials: initials(req.requested_by) };

    return {
      id: requestKey,
      title: proposalTitle(req),
      folder:
        parentSegments(
          first?.base_path ?? first?.new_path ?? first?.target.path,
        ).at(0) ?? "knowledge",
      age,
      hours,
      agent:
        req.requester_agent_name && req.asker.kind === "agent"
          ? agentNameForReader(
              t,
              req.requester_agent_name,
              { id: req.asker.sponsor, name: req.requested_by },
              viewerPersonId ? { id: viewerPersonId } : undefined,
            )
          : (req.requester_agent_name ?? req.requested_by),
      harness: harnessOf(req),
      sponsor: req.requested_by,
      ...(person ? { person } : {}),
      rationale: first?.rationale ?? "",
      group: readerGroup(req, viewerPersonId),
      ...(mine ? { mine } : {}),
      ...(req.proposals.some((item) => rights(item).leftToAdmin)
        ? { leftToAdmin: true }
        : {}),
      ...(standing.role === "contributor" &&
      !mine &&
      req.proposals.some(changesRule)
        ? { adminDecides: true }
        : {}),
      changes,
      ...(condition ? { condition } : {}),
      ...(withdrawal ? { withdrawal } : {}),
    };
  });

  const own = ownOpen(proposalRows, viewerPersonId);
  return {
    ...(own ? { own } : {}),
    root: nextRoot,
    proposals,
    decisions,
    otherWaits,
    waiting,
    hiddenRules,
    bindings,
    waitingOnViewer: Object.fromEntries(
      detailed
        .filter(
          (req) =>
            req.status === "pending" &&
            readerGroup(req, viewerPersonId) === "you",
        )
        .map((req) => [req.key ?? req.id, req.id]),
    ),
    ...(focusedKey ? { focusedKey } : {}),
    ...(focus
      ? {
          focusedRequestId: focus.id,
        }
      : {}),
    ...(ruleLimit ? { ruleLimit } : {}),
  };
}

import { isKnowledgeProposal } from "../tables/request-notice";
import "server-only";

import { legacyProposalId } from "../api/proposal-decision";
import { projectProposalDecision } from "../views/spaces/requests/proposal-decision";

import { agentName } from "../agent-name";
import {
  erasedKnowledgeName,
  erasedProposalName,
  requestAskerName,
} from "../tables/request-name";

import { getLocale, getTranslations } from "next-intl/server";
import type { Translate } from "@lorebay/ui/messages";
import { formats } from "@lorebay/ui/format";

import {
  getKnowledgeRequest,
  listKnowledgeRequests,
  listKnowledgeRules,
  readKnowledge,
  type KnowledgeEntry,
  type KnowledgeProposalItem,
  type SpaceRequest,
  type SpaceRequestDetail,
} from "../api/knowledge";
import { initials } from "../views/people/members/model";
import {
  deriveFolderName,
  entriesIn,
  folderPathLabel,
  syntheticRulesFolderId,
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

const isolate = (value: string) => `\u2068${value}\u2069`;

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

export function whoseChange(
  req: SpaceRequest,
  viewerPersonId: string | undefined,
): ReviewProposal["mine"] {
  // Only the way back proposed after "Not me" carries a note; it is nobody's own.
  if (!viewerPersonId || req.words?.note) return undefined;
  if (req.asker.kind === "agent")
    return req.asker.sponsor.id === viewerPersonId ? "agent" : undefined;
  return req.asker.id === viewerPersonId ? "person" : undefined;
}

/** The reader's group in Review, which the bar over the library follows. */
function readerGroup(
  req: SpaceRequest,
  viewerPersonId: string | undefined,
): ReviewProposal["group"] {
  const pending = req.proposals.filter((p) => p.status === "pending");
  const outdated = pending.length > 0 && pending.every((p) => p.outdated);
  // An out-of-date change waits on nobody.
  if (!outdated && viewerPersonId && req.waits_on?.id === viewerPersonId)
    return "you";
  if (whoseChange(req, viewerPersonId)) return "agents";
  return "also";
}

const parentSegments = (path: string | null | undefined) =>
  path ? path.split("/").filter(Boolean).slice(0, -1) : [];

const leafOf = (path: string | null | undefined) =>
  path?.split("/").filter(Boolean).at(-1) ?? "";

// Core derives an entry's name from its path's last segment when no name is set.
const derivedNameOf = (path: string | null | undefined) =>
  deriveFolderName(leafOf(path));

export function namesOf(
  item: Pick<
    KnowledgeProposalItem,
    | "base_path"
    | "base_name"
    | "base_name_explicit"
    | "new_path"
    | "new_name"
    | "proposed_title"
    | "clear_name"
    | "status"
    | "target"
  >,
  baseEntry?: KnowledgeEntry,
) {
  const basePath = item.base_path ?? item.target.path;
  const baseName = item.base_name ?? baseEntry?.name ?? item.target.title;
  const proposedPath = item.new_path ?? basePath;
  // Approval derives the name from the proposed path when the name is cleared, or was never set and the path's last segment changes.
  const nameFollowsPath =
    item.clear_name === true ||
    (!item.new_name && proposedPath !== basePath && !item.base_name_explicit);
  const newName =
    (item.status === "pending" ? item.proposed_title : undefined) ||
    item.new_name ||
    (nameFollowsPath ? derivedNameOf(proposedPath) : baseName);
  return { basePath, baseName, proposedPath, newName };
}

const entryRefOf = (item: KnowledgeProposalItem) =>
  item.target.id || item.base_path || item.target.path;

const baseKeyOf = (item: KnowledgeProposalItem) =>
  `${entryRefOf(item)}:${String(item.base_version ?? "")}`;

function ageAndHours(locale: string, createdAt: string, nowMs: number) {
  const minutes = Math.max(
    0,
    Math.floor((nowMs - Date.parse(createdAt)) / 60_000),
  );
  return {
    age: formats(locale).age(minutes),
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

function declineReasonText(
  t: Translate,
  item: KnowledgeProposalItem,
): string | undefined {
  const formatted = item.reject_reason?.trim();
  if (formatted) return formatted;
  if (!item.decline_reason) return undefined;
  return item.decline_reason === "duplicate" && item.decline_duplicate_of
    ? t("web.knowledgeServer.server.duplicateOf", {
        target: isolate(
          item.decline_duplicate_of.path || item.decline_duplicate_of.key,
        ),
      })
    : t("web.knowledgeServer.server.declineReason", {
        reason: item.decline_reason,
      });
}

function mapDecision(
  t: Translate,
  locale: string,
  item: KnowledgeProposalItem,
  req: SpaceRequestDetail,
  timeZone: string,
  nowMs: number,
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
  const actor =
    item.decided_by ??
    (req.proposals.length === 1 ? req.decided_by : undefined) ??
    undefined;
  const at = item.decided_at ?? req.decided_at ?? undefined;
  return {
    kind,
    ...(kind === "approved" && item.edited ? { edited: true } : {}),
    revision: String(item.revision),
    ...(kind === "declined" ? { reason: declineReasonText(t, item) } : {}),
    ...(actor && at
      ? {
          recordedBy: {
            reviewer: {
              kind: "person",
              name: actor,
              initials: initials(actor),
            },
            at: formats(locale, timeZone).date(at, nowMs),
          },
        }
      : {}),
  };
}

function sentenceCase(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return "";
  const capped = trimmed.charAt(0).toUpperCase() + trimmed.slice(1);
  return /[.!?]$/.test(capped) ? capped : `${capped}.`;
}

function withdrawalCause(
  t: Translate,
  req: SpaceRequestDetail,
): string | undefined {
  const reason = req.reason?.trim();
  if (reason) return sentenceCase(reason);
  if (!req.cause) return undefined;
  if (req.cause === "task_ended") {
    const taskKey = req.task?.key ?? req.from_task_key;
    return t("web.knowledgeServer.server.taskEnded", {
      hasKey: taskKey ? "yes" : "no",
      key: taskKey ?? "",
    });
  }
  return t("web.knowledgeServer.server.unknownCause");
}

function mapWithdrawal(
  t: Translate,
  locale: string,
  req: SpaceRequestDetail,
  timeZone: string,
  nowMs: number,
  reader: string | undefined,
  item?: KnowledgeProposalItem,
): ProposalWithdrawal {
  const cause = withdrawalCause(t, req);
  const bareName = item?.requester_agent_name ?? req.requester_agent_name;
  const sponsor =
    req.asker.kind === "agent" &&
    (!item?.requester_agent_name || item.requester_agent_id === req.asker.id)
      ? req.asker.sponsor
      : undefined;
  const agent = bareName ? agentName(t, bareName, sponsor, reader) : undefined;
  const requester = item?.requested_by ?? req.requested_by;
  const rawActor = item?.decided_by ?? req.decided_by ?? undefined;
  const at = item?.decided_at ?? req.decided_at ?? undefined;
  // Manual withdrawals store the sponsor's person_id in decided_by even when the agent called withdraw_request; match Core's actor naming.
  const by = cause
    ? (rawActor ?? t("brand"))
    : (agent ?? rawActor ?? requester);
  const format = formats(locale, timeZone);
  const clock = at ? format.time(at) : undefined;
  const date =
    at && format.isoDay(at) !== format.isoDay(nowMs)
      ? format.date(at, nowMs)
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

function proposalTitle(t: Translate, req: SpaceRequest): string {
  if (req.proposals.length === 0 && req.words?.erased_at)
    return erasedKnowledgeName(t, req.words.erased_at);
  if (req.proposals.length > 1)
    return t("web.knowledge.proposedChanges", { count: req.proposals.length });
  const first = req.proposals[0];
  if (first?.erased) return erasedProposalName(t, first.erased);
  return (
    (first?.action === "create" && first.status === "pending"
      ? first.proposed_title
      : undefined) ??
    req.target?.title ??
    first?.new_name ??
    first?.base_name ??
    req.key ??
    t("web.knowledgeServer.server.reviewChanges")
  );
}

function waitingBar(
  t: Translate,
  locale: string,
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
    request: req.key ?? req.id,
    count,
    age: ageAndHours(locale, oldest, nowMs).age,
    ...(count === 1 && last
      ? {
          entry:
            req.proposals.length > 1
              ? namesOf(last).newName
              : proposalTitle(t, req),
        }
      : {}),
    ...(oneAsker
      ? {
          actor: requestAskerName(t, req, viewerPersonId),
          bareName: req.requester_agent_name ?? undefined,
          agent: Boolean(req.requester_agent_name),
          harness: harnessOf(req),
        }
      : {}),
    ...(group === "also" && onePerson && req.waits_on
      ? { waitsOn: req.waits_on.name }
      : {}),
  };
}

function reviewIndex(
  root: Folder,
  rows: readonly SpaceRequest[],
  standing: SpaceStanding,
  viewerPersonId: string | undefined,
) {
  const entries = new Map(entriesIn(root).map((entry) => [entry.id, entry]));
  const seen = new Set<string>();
  const byFolder = new Map<string, Set<string>>();
  const byEntry = new Map<string, number>();
  const key = (path: readonly string[]) =>
    JSON.stringify(path.map((part) => part.toLowerCase()));
  const open = rows.flatMap((row) => {
    const readable = readableRequest(row, standing, viewerPersonId);
    if (!readable || readerGroup(row, viewerPersonId) === "agents") return [];
    const proposals = readable.proposals.filter((proposal) => {
      if (
        seen.has(proposal.id) ||
        proposal.status !== "pending" ||
        proposal.outdated ||
        !canApproveProposal(proposal)
      )
        return false;
      seen.add(proposal.id);
      const entry = entries.get(proposal.target.id);
      if (entry) byEntry.set(entry.id, (byEntry.get(entry.id) ?? 0) + 1);
      const paths = [];
      if (proposal.action !== "create")
        paths.push(
          entry?.canonicalPath ??
            parentSegments(proposal.base_path ?? proposal.target.path),
        );
      if (proposal.new_path || proposal.action === "create")
        paths.push(parentSegments(proposal.new_path ?? proposal.target.path));
      if (entry?.rule || proposal.new_rule === true)
        paths.push([syntheticRulesFolderId]);
      for (const path of paths) {
        for (let length = 0; length <= path.length; length++) {
          const id = key(path.slice(0, length));
          const proposals = byFolder.get(id) ?? new Set<string>();
          proposals.add(proposal.id);
          byFolder.set(id, proposals);
        }
      }
      return true;
    });
    return proposals.length ? [{ ...readable, proposals }] : [];
  });
  function project(folder: Folder, path: readonly string[]): Folder {
    return {
      ...folder,
      reviewCount: byFolder.get(key(path))?.size ?? 0,
      entries: folder.entries.map((entry) => ({
        ...entry,
        waitingChanges: byEntry.get(entry.id) ?? 0,
      })),
      folders: folder.folders.map((child) =>
        project(child, [...path, child.id]),
      ),
    };
  }
  return {
    project: (tree: Folder) => project(tree, []),
    rows: (path: readonly string[]) => {
      if (!path.length) return open;
      const scoped = byFolder.get(key(path));
      return open.flatMap((row) => {
        const proposals = row.proposals.filter(({ id }) => scoped?.has(id));
        return proposals.length ? [{ ...row, proposals }] : [];
      });
    },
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
  target: { kind: string } | null;
}) => isKnowledgeProposal(row) || row.proposals.length > 0;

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

/** The entry's pending count and, for a reader who may review it, where its waiting band goes. */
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
  const hereWaiting = (p: KnowledgeProposalItem) => here(p) && !p.outdated;
  const open = (await readPendingChanges(namespace, space)).filter((row) =>
    row.proposals.some(here),
  );
  const approvable = open.filter((row) =>
    row.proposals.some((p) => hereWaiting(p) && canApproveProposal(p)),
  );
  const [first] = approvable;
  const own = !first
    ? open.filter((row) => Boolean(whoseChange(row, viewerPersonId)))
    : [];
  const [firstOwn] = own;
  const t = await getTranslations();
  const seenAuthors = new Map<string, string>();
  const seenActors = new Map<
    string,
    {
      name: string;
      bareName?: string;
      harness?: string;
      type: "agent" | "person";
    }
  >();
  for (const row of open) {
    if (!row.proposals.some(hereWaiting)) continue;
    const isReversal = Boolean(row.words?.note);
    const authorKey = isReversal
      ? `lorebay:${row.asker.id}`
      : `${row.asker.kind}:${row.asker.id}`;
    if (!seenAuthors.has(authorKey)) {
      const baseName = requestAskerName(t, row, viewerPersonId);
      const name = isReversal
        ? baseName
          ? t("web.knowledgeServer.server.lorebayFor", {
              brand: t("brand"),
              name: baseName,
            })
          : t("brand")
        : baseName;
      if (name) {
        seenAuthors.set(authorKey, name);
        if (!isReversal) {
          seenActors.set(authorKey, {
            name,
            bareName:
              row.asker.kind === "agent"
                ? (row.requester_agent_name ?? undefined)
                : undefined,
            harness:
              row.asker.kind === "agent"
                ? (row.asker.vendor?.code ?? row.asker.vendor?.name)
                : undefined,
            type: row.asker.kind === "person" ? "person" : "agent",
          });
        }
      }
    }
  }
  const authors = Array.from(seenAuthors.values());
  const actor =
    seenAuthors.size === 1 && seenActors.size === 1
      ? seenActors.values().next().value
      : undefined;
  return {
    entryId,
    count: open.reduce(
      (count, row) => count + row.proposals.filter(hereWaiting).length,
      0,
    ),
    authors,
    actor,
    link: first && {
      ...(opensRequest && approvable.length === 1
        ? { request: first.key ?? first.id }
        : {}),
    },
    ownLink: firstOwn && {
      ...(opensRequest && own.length === 1
        ? { request: firstOwn.key ?? firstOwn.id }
        : {}),
    },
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
    .filter((row) => readerGroup(row, viewerPersonId) === "agents")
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
  folderPath = [],
  stepUpReleased = false,
}: {
  namespace: string;
  space: string;
  root: Folder;
  timeZone: string;
  standing: SpaceStanding;
  viewerPersonId?: string;
  focusRequestKey?: string;
  includeAllOpen: boolean;
  folderPath?: readonly string[];
  stepUpReleased?: boolean;
}): Promise<KnowledgeReviewData> {
  const [t, locale] = await Promise.all([getTranslations(), getLocale()]);
  const proposalRows = await readPendingChanges(namespace, space);
  const nowMs = Date.now();
  const index = reviewIndex(root, proposalRows, standing, viewerPersonId);
  const waiting = waitingBar(
    t,
    locale,
    index.rows(folderPath),
    viewerPersonId,
    nowMs,
  );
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
    .map((row) => ageAndHours(locale, row.created_at, nowMs).hours);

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
      read = safeGet(async () => {
        const value = await call(readKnowledge, {
          namespace,
          space,
          entry,
          ...(r ? { r } : {}),
        });
        return value.not_kept_notice ? undefined : value;
      });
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
        if (p.erased || p.action === "create" || !entry) return;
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
  const rootName = t("web.knowledge.name");
  for (const live of liveEntries.values()) {
    nextRoot = mergeEntry(
      nextRoot,
      projectEntry(t, locale, live, timeZone, { namespace, space }),
    ).root;
  }
  const decisions: Record<string, Decision> = {};
  const bindings: Record<string, ProposalChangeBinding> = {};
  const proposals: ReviewProposal[] = detailed.map((req) => {
    const requestKey = req.key ?? req.id;
    const { age, hours } = ageAndHours(locale, req.created_at, nowMs);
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
      ? mapWithdrawal(t, locale, req, timeZone, nowMs, viewerPersonId)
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
    const legacyId = legacyProposalId(req.proposals, req.resolution);
    const changes: ReviewChange[] = req.proposals.map((item) => {
      if (item.erased) {
        const decision = mapDecision(t, locale, item, req, timeZone, nowMs);
        if (decision) decisions[item.id] = decision;
        return {
          id: item.id,
          takenBackBy: item.taken_back_by,
          entryId: item.target.id,
          kind: item.action === "create" ? "new" : "edit",
          title: erasedProposalName(t, item.erased),
          before: "",
          after: "",
          placement: "",
          effects: [],
          ...(item.status === "stale" ? { stale: true } : {}),
          ...(!withdrawn && item.status === "withdrawn"
            ? {
                withdrawn: mapWithdrawal(
                  t,
                  locale,
                  req,
                  timeZone,
                  nowMs,
                  viewerPersonId,
                  item,
                ),
              }
            : {}),
          erasure: {
            name: item.erased.by?.name,
            date: formats(locale, timeZone).date(item.erased.at, nowMs),
            isoDate: item.erased.at,
          },
        };
      }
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
      const placementFolder = folderPathLabel(
        nextRoot,
        targetSegments,
        rootName,
      );
      const folderName = targetSegments.length
        ? placementFolder
        : t("web.knowledge.topLevel");
      const decision = mapDecision(t, locale, item, req, timeZone, nowMs);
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
        before = `${folderPathLabel(nextRoot, fromSegments, rootName)} / ${leafChanged ? baseLeaf : baseName}`;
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
      const content = item.new_content ?? baseEntry?.content;
      // The read names file changes only in its difference lines; a changed body's line comes last.
      const changesFiles = req.words?.proposals
        ?.find(({ id }) => id === item.id)
        ?.difference.slice(0, bodyChanged ? -1 : undefined)
        .some((line) => /^(Attaches|Removes) (?!summary$)/.test(line));
      const editable =
        !changesFiles &&
        !hasOp(item.decisions, "dismiss_knowledge") &&
        item.status === "pending" &&
        !item.outdated &&
        item.hash &&
        canApproveProposal(item) &&
        (!item.rule_change || (stepUpReleased && req.short_link)) &&
        typeof content === "string" &&
        (item.action === "create" ||
          (item.action === "change" &&
            typeof baseEntry?.content === "string" &&
            liveEntries.get(entryRefOf(item))?.kind === "content"))
          ? {
              read: {
                path: proposedPath,
                name: newName,
                summary: summary ?? baseSummary,
                body: content,
                rule: proposedRule ?? existingIsRule,
                folder: placementFolder,
                folderPath: targetSegments,
              },
              inForce: {
                path: item.action === "create" ? proposedPath : basePath,
                name: item.action === "create" ? "" : baseName,
                summary: baseSummary,
                body: baseContent,
                rule: existingIsRule,
                folder:
                  item.action === "create"
                    ? placementFolder
                    : folderPathLabel(nextRoot, fromSegments, rootName),
                folderPath:
                  item.action === "create" ? targetSegments : fromSegments,
              },
            }
          : undefined;
      return {
        id: item.id,
        editable,
        edited: item.edited,
        takenBackBy: item.taken_back_by,
        decision: withdrawn
          ? undefined
          : projectProposalDecision(
              t,
              req.id,
              item,
              item.id === legacyId ? req.resolution : undefined,
            ),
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
        attached: item.attached,
        removed: item.removed,
        ...(item.action !== "delete" && item.new_content !== undefined
          ? { body: item.new_content }
          : {}),
        folderPath: targetSegments,
        placement: moves
          ? leafChanged
            ? t("web.knowledgeServer.server.movesToLeaf", {
                folder: isolate(folderName),
                leaf: isolate(newLeaf),
              })
            : t("web.knowledge.movesTo", { folder: isolate(folderName) })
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
          ? {
              withdrawn: mapWithdrawal(
                t,
                locale,
                req,
                timeZone,
                nowMs,
                viewerPersonId,
                item,
              ),
            }
          : {}),
        ...(item.status !== "pending" ? { erasable: true } : {}),
        proposalUuid: item.id,
        eraseTargetName:
          item.action === "create"
            ? item.proposed_title
            : liveEntries.get(entryRefOf(item))?.name ||
              item.target.title ||
              baseEntry?.name ||
              item.base_name ||
              item.proposed_title,
        revision: String(item.revision),
        hash: item.hash,
        ...(typeof baseEntry?.content === "string"
          ? {
              base: {
                name: baseEntry.name,
                body: baseEntry.content,
                summary: baseEntry.summary ?? "",
              },
            }
          : {}),
        ...(item.revised_at ? { revisedAt: item.revised_at } : {}),
        ...(item.rationale ? { rationale: item.rationale } : {}),
        ...(rights(item).mayTakeBack ? { mayTakeBack: true } : {}),
        ...(item.rule_change
          ? stepUpReleased && req.short_link
            ? canApproveProposal(item)
              ? { stepUp: { href: req.short_link } }
              : {}
            : { unapprovable: true }
          : {}),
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
      title: proposalTitle(t, req),
      folder:
        parentSegments(
          first?.base_path ?? first?.new_path ?? first?.target.path,
        ).at(0) ?? "knowledge",
      age,
      hours,
      agent: requestAskerName(t, req, viewerPersonId),
      bareAgentName: req.requester_agent_name ?? undefined,
      harness: harnessOf(req),
      sponsor: req.requested_by,
      ...(person ? { person } : {}),
      rationale: req.proposals.every(
        (item) => item.rationale === first?.rationale,
      )
        ? (first?.rationale ?? "")
        : "",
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
      ...(changes.length === 1 && changes[0]?.erasure
        ? { erasure: changes[0].erasure }
        : {}),
      ...(req.proposals.length === 0 && req.words?.erased_at
        ? { erasedAt: req.words.erased_at }
        : {}),
      ...(condition ? { condition } : {}),
      ...(withdrawal ? { withdrawal } : {}),
    };
  });

  const own = ownOpen(proposalRows, viewerPersonId);
  return {
    ...(own ? { own } : {}),
    root: index.project(nextRoot),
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

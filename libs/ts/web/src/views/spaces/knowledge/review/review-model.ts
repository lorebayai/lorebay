import type { ProposalDecision } from "../../../../api/proposal-decision";
import type { Translate } from "@lorebay/ui/messages";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import type { Entry, Folder, KnowledgeFolderOption } from "../library/model";
import type { ChangedFile } from "./changed-files";
import type { EntryParts } from "../editor/entry-draft";

export type ReviewEntryIntent = {
  kind: "edit-reversal";
  proposalId: string;
  changeId: string;
};

/** Who withdrew a proposal or request, why, when, and who was notified. */
export interface ProposalWithdrawal {
  /** Product or system cause sentence when the product withdrew it. */
  cause?: string;
  /** Asking agent notified of a product withdrawal (renders `"<agent> was told."`). */
  told?: string;
  /** Actor named in withdrawal provenance or `"<actor> withdrew ..."` when known. */
  by?: string;
  /** Request key shown in the outcome sentence when withdrawn manually (e.g. `"R-12"`). */
  requestKey?: string;
  /** Formatted clock time in the reader's language and zone (e.g. `"11:02 AM"`). */
  clock?: string;
  /** Formatted calendar date outside today in the reader's zone (e.g. `"Nov 25"`). */
  date?: string;
  /** ISO timestamp for semantic `<time dateTime>`. */
  isoDate?: string;
}

export interface ProposalErasure {
  name?: string;
  date: string;
  isoDate: string;
}

export interface ReviewChange {
  erasure?: ProposalErasure;
  id: string;
  title: string;
  entryId: string;
  kind: "edit" | "new" | "move" | "rename" | "remove" | "rule";
  name?: string;
  summary?: string;
  summaryBefore?: string;
  rule?: boolean;
  /** The entry is a Rule before the change. */
  ruleBefore?: boolean;
  /** The entry's title before a change that renames it. */
  nameBefore?: string;
  /** The entry's new path, when the change gives its last segment a new word. */
  address?: string;
  before: string;
  after: string;
  /** `before` and `after` name the change, and the entry's text stays. */
  textUnchanged?: boolean;
  key?: string;
  path?: string;
  /** The entry version the change was written for. */
  writtenFor?: number;
  context?: string;
  placement: string;
  effects: readonly string[];
  attached?: readonly ChangedFile[];
  removed?: readonly ChangedFile[];
  /** Other entries whose links stop working once this is approved. */
  breaks?: readonly { entry: string; links: number }[];
  similar?: readonly string[];
  stale?: boolean;
  staleReason?: "removed";
  staleRevision?: string;
  destinationFolder?: string;
  destinationPath?: readonly string[];
  /** The entry's new last path segment, when a move changes it. */
  destinationSlug?: string;
  /** The entry's whole text once approved, when the change rewrites it. */
  body?: string;
  /** The folder the entry sits in once approved. */
  folderPath?: readonly string[];
  /** Populated when an individual change inside an active batch was withdrawn. */
  withdrawn?: ProposalWithdrawal;
  takenBackBy?: string;
  decision?: ProposalDecision;
  revision?: string;
  /** The approval hash, which covers the entry's text where the change leaves it alone. */
  hash?: string;
  /** The entry as it stood when `hash` was taken. */
  base?: { name: string; body: string; summary: string };
  /** Set when the reader may edit the proposed text and approve it. */
  editable?: {
    read: EntryParts;
    inForce: EntryParts;
  };
  /** The text under `hash` is already the reader's own edit of the proposal. */
  edited?: boolean;
  revisedAt?: string;
  rationale?: string;
  stepUp?: { href?: string };
  /** This server offers no way to approve the change. */
  unapprovable?: boolean;
  /** Pending, and the reader gets no approve decision for it. */
  noApproveDecision?: boolean;
  /** Pending, and the reader gets no decision that declines it. */
  noDeclineDecision?: boolean;
  /** The reader wrote it and may still take it back. */
  mayTakeBack?: boolean;
  /** Non-erased decided or stale-removed proposal that an Owner can erase. */
  erasable?: boolean;
  /** Exact name Core validates before erasing this proposal. */
  eraseTargetName?: string;
  /** Proposal UUID for erase requests. */
  proposalUuid?: string;
}

export interface ReviewProposal {
  id: string;
  title: string;
  folder: string;
  age: string;
  hours: number;
  agent: string;
  bareAgentName?: string;
  harness?: string;
  sponsor: string;
  /** Set when a person, not an agent, wrote the proposal. */
  person?: { name: string; initials: string };
  /** The reason every change shares, empty when they differ. */
  rationale: string;
  group: "you" | "also" | "agents";
  /** Set on the reader's own: written by hand, or by their agent. */
  mine?: "person" | "agent";
  /** The reader's role leaves approving their own change to an owner or admin. */
  leftToAdmin?: boolean;
  /** Someone else's Rule change, opened by a reader who can't decide it. */
  adminDecides?: boolean;
  changes: readonly ReviewChange[];
  condition?: "revised" | "own-party" | "decided" | "reversing" | "viewer";
  settlement?: {
    name: string;
    initials: string;
    date: string;
    isoDate: string;
  };
  erasedAt?: string;
  /** Who erased the proposal's text, rationale and difference, and when; its decision record stays. */
  erasure?: ProposalErasure;
  /** Withdrawal details when the request or every proposal in it was withdrawn. */
  withdrawal?: ProposalWithdrawal;
}

const isolate = (value: string) => `\u2068${value}\u2069`;

/** The translated name of the root Knowledge library. */
export function knowledgeRootName(t: Translate) {
  return t("web.knowledge.name");
}

/** The translated count of proposed Knowledge changes. */
export function proposedChangesText(t: Translate, count: number) {
  return t("web.knowledge.proposedChanges", { count });
}

function decideTarget(
  proposal: ReviewProposal,
  left: readonly ReviewChange[],
): { count: number } | { title: string } {
  const approvable = left.filter((change) => !change.noApproveDecision);
  // A reader who can only decline still needs a count of what is open.
  const counted = approvable.length ? approvable : left;
  const batch = proposal.changes.length > 1;
  if (batch && counted.length > 1) return { count: counted.length };
  return { title: isolate((batch && counted[0]?.title) || proposal.title) };
}

/** Names what is left to decide: a batch's own title counts its decided changes too. */
export function leftToDecide(
  t: Translate,
  proposal: ReviewProposal,
  left: readonly ReviewChange[],
  one: string,
) {
  const target = decideTarget(proposal, left);
  if ("count" in target) return t("web.knowledge.proposedChanges", target);
  return t("web.knowledge.changeTo", { count: one, title: target.title });
}

/** Whole sentence naming what is left to review. */
export function reviewLeftToDecide(
  t: Translate,
  proposal: ReviewProposal,
  left: readonly ReviewChange[],
  one: string,
) {
  const target = decideTarget(proposal, left);
  if ("count" in target)
    return t("web.knowledgeReview.focusedReview.reviewProposedChanges", target);
  return t("web.knowledgeReview.focusedReview.reviewChangeTo", {
    count: one,
    title: target.title,
  });
}

export function reversalApplies(
  body: string,
  change: Pick<ReviewChange, "before">,
) {
  return (
    Boolean(change.before) &&
    body.includes(change.before) &&
    body.indexOf(change.before) === body.lastIndexOf(change.before)
  );
}

export interface ReviewEdits {
  after?: string;
  name?: string;
  destinationPath?: readonly string[];
}

export interface Decision extends ReviewEdits {
  edited?: boolean;
  kind: "approved" | "declined";
  recordedBy?: { reviewer: ReviewContext["reviewer"]; at: string };
  reason?: string;
  declineValue?: ReasonFieldValue;
  revision?: string;
}

export type Decisions = Readonly<Partial<Record<string, Decision>>>;
export type ReviewDrafts = Readonly<Partial<Record<string, ReviewEdits>>>;

export type RuleLimit =
  { used: number; max: number } | { share: number; max: number };

export interface ReviewContext {
  space: { name: string; href: string };
  folderName: string;
  reviewer: { kind: "person"; name: string; initials: string };
  entries: readonly Entry[];
  baseHref: string;
  webBase?: string;
  navigation: RouteNavigation;
  folders: readonly KnowledgeFolderOption[];
  preview: (proposal: ReviewProposal, decisions: Decisions) => Folder;
  ruleLimit?: RuleLimit;
  entryHref?: (id: string) => string | undefined;
}

export interface ReviewOpening {
  viewed: readonly string[];
  end?: boolean;
  collapsed?: boolean;
  preview?: boolean;
  form?: "edit" | "decline";
  confirmation?: boolean;
}

export function existingRule(
  change: ReviewChange,
  context: Pick<ReviewContext, "entries">,
) {
  return context.entries.find(
    (entry) =>
      entry.id === change.entryId &&
      entry.rule &&
      !entry.proposed &&
      !entry.removed,
  );
}

export function isRuleChange(change: ReviewChange, context: ReviewContext) {
  return (
    change.kind === "rule" ||
    change.rule !== undefined ||
    Boolean(existingRule(change, context)) ||
    (change.kind === "new" &&
      context.entries.some(({ id, rule }) => id === change.entryId && rule))
  );
}

export function folderLabel(
  folders: readonly KnowledgeFolderOption[],
  path: readonly string[],
) {
  return folders.find((folder) => folder.path.join("/") === path.join("/"))
    ?.label;
}

export function summaryRevision(change: ReviewChange) {
  return change.summary !== undefined &&
    change.summaryBefore !== undefined &&
    change.summary !== change.summaryBefore
    ? { before: change.summaryBefore, after: change.summary }
    : undefined;
}

export function reviewAfter(
  change: ReviewChange,
  edits: ReviewEdits | undefined,
  context: ReviewContext,
) {
  if (change.kind === "move" && edits?.destinationPath) {
    const destination = folderLabel(context.folders, edits.destinationPath);
    const entry = context.entries.find(({ id }) => id === change.entryId);
    if (destination && entry) return `${destination} / ${entry.name}`;
  }
  if (change.kind === "rename") return edits?.name ?? change.after;
  return edits?.after ?? change.after;
}

export function previewApprovals(
  proposal: ReviewProposal,
  decisions: Decisions,
  drafts: ReviewDrafts,
  selectedId?: string,
) {
  const standing = proposalDecisions(proposal, decisions);
  return {
    ...decisions,
    ...Object.fromEntries(
      proposal.changes.flatMap((change) =>
        !change.stale &&
        !change.withdrawn &&
        (!selectedId || selectedId === change.id) &&
        !standing[change.id]
          ? [
              [
                change.id,
                {
                  kind: "approved",
                  revision: changeRevision(change),
                  ...drafts[change.id],
                } satisfies Decision,
              ],
            ]
          : [],
      ),
    ),
  };
}

export function changeRevision(change: ReviewChange) {
  return (
    change.revision ??
    [
      change.kind,
      ...(change.rule === undefined ? [] : [String(change.rule)]),
      change.entryId,
      change.title,
      ...(change.name === undefined ? [] : [change.name]),
      change.summary ?? "",
      ...(change.summaryBefore === undefined ? [] : [change.summaryBefore]),
      change.before,
      change.after,
      change.placement,
      ...(change.destinationPath ?? []),
      ...change.effects,
      ...(change.breaks ?? []).map(
        ({ entry, links }) => `${String(links)} ${entry}`,
      ),
    ]
      .map((text) => `${String(text.length)}:${text}`)
      .join("")
  );
}

export function reviewChangeKey(proposalId: string, change: ReviewChange) {
  return [proposalId, change.id, changeRevision(change)]
    .map((value) => `${String(value.length)}:${value}`)
    .join("");
}

export function decisionFor(change: ReviewChange, decisions: Decisions) {
  const decision = decisions[change.id];
  if (!decision) return undefined;
  if (decision.revision === undefined && change.revision === undefined)
    return decision;
  return decision.revision === changeRevision(change) ? decision : undefined;
}

/** The decision standing on each change: a revised change drops its old one, an erased proposal keeps every recorded one. */
export function proposalDecisions(
  proposal: ReviewProposal,
  decisions: Decisions,
): Decisions {
  return Object.fromEntries(
    proposal.changes.map((change) => [
      change.id,
      proposal.erasure || change.erasure
        ? decisions[change.id]
        : decisionFor(change, decisions),
    ]),
  );
}

export function proposalRevision(proposal: ReviewProposal) {
  return [
    proposal.id,
    proposal.condition ?? "",
    proposal.erasure ? "erased" : "",
    proposal.withdrawal ? "withdrawn" : "",
    ...proposal.changes.flatMap((change) => [
      change.id,
      change.kind,
      ...(change.rule === undefined ? [] : [String(change.rule)]),
      change.stale ? "stale" : "",
      ...(change.staleReason ? [change.staleReason] : []),
      change.withdrawn ? "withdrawn" : "",
      changeRevision(change),
      change.before,
      change.after,
      change.summary ?? "",
      ...(change.summaryBefore === undefined ? [] : [change.summaryBefore]),
    ]),
  ]
    .map((value) => `${String(value.length)}:${value}`)
    .join("");
}

export type ChangeStatusCode =
  | "needsRedoing"
  | "withdrawn"
  | "declined"
  | "editedAndApproved"
  | "approved"
  | "viewed"
  | "notViewed";

export type DecisionStatusCode = "declined" | "editedAndApproved" | "approved";

export function decisionStatusCode(decision: Decision): DecisionStatusCode {
  if (decision.kind === "declined") return "declined";
  if (
    decision.edited ||
    decision.after !== undefined ||
    decision.name !== undefined ||
    decision.destinationPath
  )
    return "editedAndApproved";
  return "approved";
}

export function changeStatusCode(
  decision: Decision | undefined,
  viewed: boolean | undefined,
  stale?: boolean,
  withdrawn?: boolean,
): ChangeStatusCode | undefined {
  if (stale && !decision && !withdrawn) return "needsRedoing";
  if (withdrawn) return "withdrawn";
  if (decision) return decisionStatusCode(decision);
  if (viewed === undefined) return undefined;
  return viewed ? "viewed" : "notViewed";
}

export function changeStatus(
  t: Translate,
  decision: Decision | undefined,
  viewed: boolean | undefined,
  stale?: boolean,
  withdrawn?: boolean,
) {
  const status = changeStatusCode(decision, viewed, stale, withdrawn);
  return status ? t("web.knowledge.status", { status }) : undefined;
}

/** What an out-of-date change says to this reader. */
export function redoLine(
  t: Translate,
  mine: ReviewProposal["mine"],
  agent: string,
  declinable: boolean,
  mayTakeBack: boolean,
) {
  return t("web.knowledge.redoLine", {
    mine: mine ?? "other",
    agent: isolate(agent),
    declinable: declinable ? "yes" : "no",
    mayTakeBack: mayTakeBack ? "yes" : "no",
  });
}

/** A change longer than this is shown whole, so the band can't stand for the rest of it. */
const wholeTextWords = 200;

function changedWords(before: string, after: string) {
  const words = (value: string) => value.split(/\s+/u).filter(Boolean);
  const left = new Map<string, number>();
  for (const word of words(before)) left.set(word, (left.get(word) ?? 0) + 1);
  let added = 0;
  for (const word of words(after)) {
    const count = left.get(word);
    if (count) left.set(word, count - 1);
    else added += 1;
  }
  return [...left.values()].reduce((sum, count) => sum + count, added);
}

export function shownWhole(before: string, after: string) {
  return changedWords(before, after) > wholeTextWords;
}

"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  CheckPip,
  CheckPipsTrack,
  type CheckPipState,
} from "@lorebay/ui/check-pips";
import { DescriptionList } from "@lorebay/ui/description-list";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Link } from "@lorebay/ui/link";
import { LtrValue } from "@lorebay/ui/ltr-value";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { Notice } from "@lorebay/ui/notice";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { StatusLabel } from "@lorebay/ui/status-label";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useFormats } from "@lorebay/ui/format";
import {
  useContext,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import type {
  DecisionReview,
  KnowledgeReview,
  ReviewEvidence,
} from "../../../../api/decision-review";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type { DecisionDetails, Request } from "../request";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { goalDate, money } from "../../goals/goal-page/goal-model";
import {
  deriveFolderName,
  folderPathLabel,
} from "../../knowledge/library/model";
import {
  actText,
  ChangeToDecide,
  topLevelText,
  writtenForText,
  type ChangeAct,
  type ChangeFacts,
} from "../../knowledge/review/change-to-decide";
import { TakeBack } from "../../knowledge/review/review-change-actions";
import { redoLine } from "../../knowledge/review/review-model";
import { declineKnowledge, ReasonForm } from "./decision-reason";

import { keepTogether } from "../../space-words";
import { markedRevision } from "./marked-difference";
import decisionCss from "./decision-view.module.css";
import css from "./review-evidence.module.css";

type ReviewNavigation = { navigation: RouteNavigation; spaceId: string };
/** Level of the evidence's own heading; its sub-headings sit one below. */
export type EvidenceHeadingLevel = 2 | 3;
const headingTags = { 2: "h2", 3: "h3", 4: "h4" } as const;
export type KnowledgeReviewActions = {
  approve: (id: string) => (() => void) | undefined;
  decline: (
    id: string,
  ) => ((reason: string, fields?: DecisionDetails) => void) | undefined;
  /** Set where the reader may take the change back. */
  takeBack?: (id: string) => (() => Promise<GoalDecisionResult>) | undefined;
};

function ReviewLink({
  url,
  navigation,
  spaceId,
  children,
}: ReviewNavigation & { url?: string | null; children: ReactNode }) {
  const base = useContext(FrameWebBase);
  const href = allowedRouteHref(base, navigation, url ?? undefined, undefined, {
    spaceId: spaceId || undefined,
  });
  return href ? (
    <Link
      href={href}
      onClick={(event) => {
        followRouteLink(event, href, navigation.onNavigate);
      }}
    >
      {children}
    </Link>
  ) : (
    children
  );
}

function Evidence({
  fact,
  ...context
}: ReviewNavigation & { fact: ReviewEvidence }) {
  return (
    <p className={css.muted}>
      <ReviewLink {...context} url={fact.href}>
        {fact.label}
      </ReviewLink>
      {fact.attached && keepTogether(` · ${fact.attached}`)}
    </p>
  );
}

function TextLines({ lines }: { lines: readonly string[] }) {
  return (
    <ul className={css.lines} role="list">
      {lines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  );
}

/** A row that names its evidence and says how much it holds; a section with nothing in it doesn't open. */
function EvidenceSection({
  label,
  holds,
  heading: Heading,
  defaultOpen,
  children,
}: {
  label: string;
  holds?: ReactNode;
  heading: "h3" | "h4";
  defaultOpen?: boolean;
  children?: ReactNode;
}) {
  const head = (
    <span className={css.sectionHead}>
      <span>{label}</span>
      <span className={css.sectionMeta}>{holds}</span>
    </span>
  );
  if (!children)
    return (
      <div className={css.section}>
        <Heading className={css.empty}>{head}</Heading>
      </div>
    );
  return (
    <Disclosure defaultOpen={defaultOpen} className={css.section}>
      <Heading>
        <DisclosureTrigger className={css.trigger}>{head}</DisclosureTrigger>
      </Heading>
      <DisclosurePanel className={css.panel}>
        <div className={css.body}>{children}</div>
      </DisclosurePanel>
    </Disclosure>
  );
}

type ResultRead = Extract<DecisionReview, { kind: "result" }>;
type Verified = ResultRead["task"]["result"]["verified"][number];

const verifiedStates = {
  checked: "checked",
  claimed_pass: "claimed-pass",
  failed: "failed",
  not_run: "not-run",
} as const;
const relatedReviews = {
  unreviewed: "to-review",
  accepted: "accepted",
  changes_requested: "returned",
  declined: "declined",
} as const;
const confidenceLevels = { high: "High", medium: "Medium", low: "Low" };
const fileRoles = {
  requested: "Requested",
  supporting: "Supporting",
  link: "Link",
};
const noneStated = "None stated";

function NoneStated({ words = noneStated }: { words?: string }) {
  return <span className={css.muted}>{words}</span>;
}

function newestFirst(outcomes: Verified["outcomes"]) {
  return [...outcomes].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
}

/** The newest outcome that gives the item its state. */
function decidingOutcome({ state, outcomes }: Verified) {
  if (state === "not_run") return undefined;
  return newestFirst(outcomes).find(({ independent, pass }) =>
    state === "failed" ? !pass : pass && independent === (state === "checked"),
  );
}

function VerifiedItem({
  item,
  agent,
  checkpoint,
  ...context
}: ReviewNavigation & {
  item: Verified;
  agent: { id: string; name: string };
  checkpoint: ReactNode;
}) {
  const outcomes = newestFirst(item.outcomes);
  const deciding = decidingOutcome(item);
  const failed = item.state === "failed";
  const finding = failed
    ? [deciding && `Failure reported by ${deciding.by.name}`, deciding?.note]
        .filter(Boolean)
        .join(" · ")
    : deciding?.by.id !== agent.id && deciding?.by.name;
  const claims =
    item.outcome ||
    item.evidence ||
    (item.state === "claimed_pass" && !finding);
  return (
    <li className={css.item}>
      <span className={css.itemName}>
        <VisuallyHidden>{item.key} </VisuallyHidden>
        {item.what}
      </span>
      <StatusLabel
        className={css.itemState}
        object="verified"
        state={verifiedStates[item.state]}
      />
      {finding && <p className={css.muted}>{keepTogether(finding)}</p>}
      {failed && deciding?.evidence && (
        <Evidence {...context} fact={deciding.evidence} />
      )}
      {claims && (
        <p className={css.muted}>
          {item.outcome ? (
            <>
              {agent.name} says <q>{item.outcome}</q>
            </>
          ) : (
            `${agent.name}’s outcome · ${noneStated}`
          )}
        </p>
      )}
      {item.evidence && <Evidence {...context} fact={item.evidence} />}
      {checkpoint && <div>{checkpoint}</div>}
      {!!outcomes.length && (
        <Disclosure>
          <DisclosureTrigger variant="inline">
            {outcomes.length === 1
              ? "1 outcome"
              : `${String(outcomes.length)} outcomes`}
          </DisclosureTrigger>
          <DisclosurePanel className={css.panel}>
            <ul
              role="list"
              className={css.outcomes}
              aria-label={`Outcomes for ${item.key}`}
            >
              {outcomes.map((outcome, index) => (
                <li key={index}>
                  <p>
                    {keepTogether(
                      `${outcome.by.name} · ${outcome.pass ? "Pass" : "Failure"} · ${outcome.independent ? "Independent" : "Reported"} · `,
                    )}
                    <RelativeTime dateTime={outcome.at} />
                  </p>
                  {outcome.note && <p dir="auto">{outcome.note}</p>}
                  {outcome.evidence && (
                    <Evidence {...context} fact={outcome.evidence} />
                  )}
                </li>
              ))}
            </ul>
          </DisclosurePanel>
        </Disclosure>
      )}
    </li>
  );
}

export function ResultReview({
  review,
  phone,
  renderCheckpoint,
  headingLevel = 3,
  label = "Result review",
  ...context
}: ReviewNavigation & {
  headingLevel?: EvidenceHeadingLevel;
  /** The region's accessible name; distinct when two reviews share a page. */
  label?: string;
  review: ResultRead;
  phone: boolean;
  renderCheckpoint?: (checkpoint: string) => ReactNode;
}) {
  const { task } = review;
  const { result } = task;
  const Title = headingTags[headingLevel];
  const section = { heading: headingLevel === 2 ? "h3" : "h4" } as const;
  const withHidden = result.deliverables.filter(({ hidden }) => hidden.length);
  const failed = result.verified.filter(({ state }) => state === "failed");
  const count = (items: readonly unknown[]) => items.length || noneStated;
  const asked = result.open.filter(({ passage }) => passage);
  const notes = result.open.filter(({ passage }) => !passage);
  const pipsStates = result.verified
    .map(({ state }) =>
      state === "checked"
        ? ("passed" as const)
        : state === "claimed_pass"
          ? ("says" as const)
          : state === "failed"
            ? ("failed" as const)
            : ("unchecked" as const),
    )
    .sort(
      (a, b) =>
        ["passed", "says", "failed", "unchecked"].indexOf(a) -
        ["passed", "says", "failed", "unchecked"].indexOf(b),
    );
  const checkedCount = pipsStates.filter((state) => state === "passed").length;
  const checksWords = result.verified.length
    ? task.verified_count.trim() ||
      `${String(checkedCount)} of ${String(result.verified.length)} checked`
    : noneStated;
  const AskedHeading = section.heading;
  return (
    <section aria-label={label} className={css.review}>
      <Title className={css.title}>Result version {result.version}</Title>
      <p>{result.headline}</p>
      {asked.length > 0 && (
        <div className={css.asked}>
          <AskedHeading className={css.askedTitle}>Asked</AskedHeading>
          <ul className={css.askedList} role="list">
            {asked.map(({ text, passage }, index) => (
              <li key={index} className={css.askedItem}>
                <span className={css.askedPassage}>
                  <ReviewLink {...context} url={passage?.href}>
                    {passage?.label}
                  </ReviewLink>
                  {passage?.attached && keepTogether(` · ${passage.attached}`)}
                </span>
                <div className={css.askCard}>
                  <strong>{task.agent.name} asks</strong>
                  <q>{text}</q>
                </div>
              </li>
            ))}
          </ul>
          <div className={css.askedChecks}>
            <span>Tested</span>
            {pipsStates.length > 0 && (
              <CheckPipsTrack variant="task" states={pipsStates} />
            )}
            {pipsStates.length > 0 && <span aria-hidden="true">·</span>}
            <span>{checksWords}</span>
          </div>
        </div>
      )}
      <div className={css.sections}>
        <EvidenceSection
          {...section}
          label="Deliverables"
          holds={
            withHidden.length
              ? keepTogether(
                  `${String(result.deliverables.length)} · ${String(withHidden.length)} with hidden text`,
                )
              : count(result.deliverables)
          }
        >
          {!!result.deliverables.length && (
            <ul className={css.items} role="list">
              {result.deliverables.map((file) => (
                <li key={file.id} className={css.item}>
                  <span className={css.itemName}>
                    <span className={css.key}>{file.key}</span>{" "}
                    <ReviewLink {...context} url={file.short_link}>
                      {file.name}
                    </ReviewLink>
                  </span>
                  <span className={[css.itemState, css.muted].join(" ")}>
                    {fileRoles[file.role]}
                  </span>
                  {file.tombstone && (
                    <p className={css.muted}>{file.tombstone}</p>
                  )}
                  {!!file.hidden.length && (
                    <div>
                      <p className={css.muted}>Hidden text</p>
                      <TextLines lines={file.hidden} />
                    </div>
                  )}
                </li>
              ))}
            </ul>
          )}
        </EvidenceSection>
        <EvidenceSection
          {...section}
          label="Decisions"
          holds={count(result.decisions)}
        >
          {!!result.decisions.length && (
            <ul className={css.items} role="list">
              {result.decisions.map(({ text, checkpoint }, index) => (
                <li key={index}>
                  <p dir="auto">{text}</p>
                  {checkpoint && renderCheckpoint?.(checkpoint)}
                </li>
              ))}
            </ul>
          )}
        </EvidenceSection>
        <EvidenceSection
          {...section}
          label="Tested"
          holds={
            failed.length
              ? keepTogether(
                  `${task.verified_count} · ${String(failed.length)} failed`,
                )
              : result.verified.length
                ? task.verified_count
                : noneStated
          }
          defaultOpen={!phone}
        >
          {!!result.verified.length && (
            <ul className={css.items} role="list">
              {result.verified.map((item) => (
                <VerifiedItem
                  key={item.key}
                  {...context}
                  item={item}
                  agent={task.agent}
                  checkpoint={
                    item.checkpoint && renderCheckpoint?.(item.checkpoint)
                  }
                />
              ))}
            </ul>
          )}
        </EvidenceSection>
        <EvidenceSection
          {...section}
          label="Reviewer notes"
          holds={count(notes)}
        >
          {!!notes.length && (
            <ul className={css.items} role="list">
              {notes.map(({ text, checkpoint }, index) => (
                <li key={index}>
                  <p dir="auto">{text}</p>
                  {checkpoint && renderCheckpoint?.(checkpoint)}
                </li>
              ))}
            </ul>
          )}
        </EvidenceSection>
        <DescriptionList
          className={css.facts}
          items={[
            {
              term: "Next step",
              description: result.next || <NoneStated />,
            },
            ...(result.confidence
              ? [
                  {
                    term: "Confidence",
                    description: (
                      <>
                        {confidenceLevels[result.confidence.level]}
                        {result.confidence.reason.trim() && (
                          <p className={css.muted}>
                            {task.agent.name} says{" "}
                            <q>{result.confidence.reason}</q>
                          </p>
                        )}
                      </>
                    ),
                  },
                ]
              : []),
          ]}
        />
        <EvidenceSection
          {...section}
          label="Related tasks"
          holds={count(task.related_tasks)}
        >
          {!!task.related_tasks.length && (
            <ul className={css.items} role="list">
              {task.related_tasks.map((entry) => (
                <li key={entry.task_id} className={css.item}>
                  <span className={css.itemName}>
                    <span className={css.key}>{entry.key}</span> {entry.title}
                  </span>
                  <StatusLabel
                    className={css.itemState}
                    object="review"
                    state={relatedReviews[entry.review]}
                  />
                </li>
              ))}
            </ul>
          )}
        </EvidenceSection>
      </div>
    </section>
  );
}

// The named logo writes Lorebay's name for a tool, which can differ from the one sent.
function AgentAuthor({ name, tool }: { name: string; tool: string }) {
  return (
    <>
      <bdi>{name}</bdi> (
      <span aria-hidden="true">
        <HarnessLogo harness={tool} namedBy={tool} presentation="nested" />
        {"\u00A0"}
      </span>
      <bdi>{tool}</bdi>)
    </>
  );
}

function proposalAuthor(proposer: KnowledgeReview["proposed_by"]) {
  if (proposer.kind === "lorebay") return "Lorebay";
  if (proposer.kind === "agent" && proposer.vendor)
    return <AgentAuthor name={proposer.name} tool={proposer.vendor.name} />;
  return proposer.name;
}

const proposalStates = {
  open: undefined,
  approved: "Approved",
  declined: "Declined",
  withdrawn: "Withdrawn",
  dismissed: "Dismissed",
  stale: "Stale",
};

function ProposedBy({
  author,
  person,
  at,
}: {
  author: ReactNode;
  person: string;
  at: string;
}) {
  return (
    <p className={css.muted}>
      Proposed by {author} for {person}
      {keepTogether(" · ")}
      <RelativeTime dateTime={at} />
    </p>
  );
}

function LargeText({
  what,
  size,
  budget,
}: {
  what: string;
  size: number;
  budget: number;
}) {
  const { number } = useFormats();
  return (
    <p className={css.muted}>
      {what} is {number(size)} characters. The read can show up to{" "}
      {number(budget)}.
    </p>
  );
}

const oneSpace = (text: string) => text.replace(/\s+/gu, " ").trim();

/** The body's marked rows as one comparison, and a change of spacing alone as the server's marks. */
function textChange(difference: readonly string[]) {
  const spacing: string[] = [];
  const body: { before: string; after: string }[] = [];
  for (const row of difference) {
    const { before, after, marked } = markedRevision(row);
    if (!marked) continue;
    // DiffView drops line breaks, so a change of spacing alone keeps the server's marks.
    if (oneSpace(before) === oneSpace(after)) spacing.push(row);
    else body.push({ before, after });
  }
  return {
    spacing,
    body: body.length
      ? {
          before: body.map(({ before }) => before).join("\n\n"),
          after: body.map(({ after }) => after).join("\n\n"),
        }
      : undefined,
  };
}

type Proposal = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["proposals"][number];

// The lines above say what these rows of Core's say; any other row is a server's own, such as a file's.
const saidRow =
  /^(Creates |Moves .+ to |Name: |Summary: |(Becomes a|Takes off) Rule$|Removes summary$)/u;

/** The server's other rows and the files the entry will hold, as links. */
function Attached({
  rows = [],
  files,
  ...context
}: ReviewNavigation & {
  rows?: readonly string[];
  files: NonNullable<Proposal["change"]["entry"]>["files"];
}) {
  const attaches = (name: string) => `Attaches ${name}`;
  const others = rows.filter(
    (row) => !files.some(({ name }) => row === attaches(name)),
  );
  if (!files.length && !others.length) return null;
  return (
    <ul className={css.lines} role="list">
      {files.map((file) => (
        <li key={file.id} dir="auto">
          {rows.includes(attaches(file.name)) ? (
            "Attaches "
          ) : (
            <>
              <span className={css.key}>{file.key}</span>{" "}
            </>
          )}
          <ReviewLink {...context} url={file.short_link}>
            {file.name}
          </ReviewLink>
        </li>
      ))}
      {others.map((row) => (
        <li key={row} dir="auto">
          {row}
        </li>
      ))}
    </ul>
  );
}

const segments = (path: string) => path.split("/").filter(Boolean);
const parentPath = (path: string) => segments(path).slice(0, -1).join("/");
const leaf = (path: string) => segments(path).at(-1) ?? "";

/** What approving does besides changing the text, read from the entry before and after. */
function proposalFacts(
  { before, change: { entry }, effects, rule_change }: Proposal,
  { around, topLevel }: { around?: { named?: boolean }; topLevel: string },
): ChangeFacts {
  const facts: ChangeFacts = {
    effects,
    removes: !entry,
    rule:
      entry?.rule && !before?.rule
        ? "becomes"
        : before?.rule && !entry?.rule
          ? "stops"
          : around && rule_change
            ? "changes"
            : undefined,
  };
  if (!entry) return facts;
  const parents = segments(entry.path).slice(0, -1);
  const folder = parents.length
    ? folderPathLabel(undefined, parents, topLevel)
    : topLevel;
  if (!before)
    return {
      ...facts,
      goesIn: folder,
      // A request's question names a new entry by its path, which can differ from its title.
      title:
        around?.named && entry.name !== deriveFolderName(leaf(entry.path))
          ? entry.name
          : undefined,
    };
  return {
    ...facts,
    movesTo:
      parentPath(before.path) === parentPath(entry.path) ? undefined : folder,
    address: leaf(before.path) === leaf(entry.path) ? undefined : entry.path,
    title: before.name === entry.name ? undefined : entry.name,
    summary:
      before.summary === entry.summary
        ? undefined
        : { before: before.summary, after: entry.summary },
  };
}

export function KnowledgeProposal({
  proposal,
  entries,
  phone,
  approve,
  decline,
  canDecline = false,
  takeBack,
  suspended,
  around,
  headingLevel = 3,
  ...context
}: ReviewNavigation & {
  /** Set where the page already gives the space and the asker: its why, and whether it names this proposal. */
  around?: { why?: string; named?: boolean };
  headingLevel?: EvidenceHeadingLevel;
  proposal: Proposal;
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
  phone: boolean;
  approve?: () => void;
  decline?: ReturnType<KnowledgeReviewActions["decline"]>;
  /** Tells the outdated notice that the parent offers Decline without rendering a button here. */
  canDecline?: boolean;
  takeBack?: ReturnType<NonNullable<KnowledgeReviewActions["takeBack"]>>;
  suspended?: boolean;
}) {
  const t = useTranslations();
  const [declining, setDeclining] = useState(false);
  const heading = useRef<HTMLButtonElement>(null);
  const declineButton = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const { change, proposed_by: proposer, before } = proposal;
  const { entry } = change;
  const byHand = proposal.mine === "person";
  const open = proposal.state === "open";
  const outdated = proposal.out_of_date || proposal.unfit;
  // Their own hand change is taken back, not declined, once it is out of date or someone else's to approve.
  const declines =
    byHand && open && (outdated || proposal.leftToAdmin) ? undefined : decline;
  const declinable =
    byHand && open && (outdated || proposal.leftToAdmin)
      ? false
      : Boolean(declines || canDecline);
  const line = !open
    ? undefined
    : proposal.unfit
      ? "The entry changed since, so this can’t be undone here. Edit the entry, or dismiss this."
      : proposal.out_of_date && proposer.kind !== "lorebay"
        ? redoLine(t, proposal.mine, proposer.name, declinable, !!takeBack)
        : proposal.leftToAdmin
          ? `${byHand ? "You" : "Your agent"} proposed this, so an owner or admin approves it.`
          : proposal.unlisted === "rule"
            ? t("web.requests.whoDecides.rule")
            : proposal.unlisted && t("web.requests.whoDecides.viewer");
  const Title = headingTags[headingLevel];
  // Without a title of its own, the evidence's headings sit where the title would.
  const sub = around?.named ? headingLevel : headingLevel === 2 ? 3 : 4;
  const Sub = headingTags[sub];
  const section = { heading: sub === 4 ? "h4" : "h3" } as const;
  const actionSize = phone ? "touch" : "sm";
  const tooLarge = Array.isArray(change.difference)
    ? undefined
    : change.difference.too_large;
  const rows = Array.isArray(change.difference) ? change.difference : [];
  const { spacing, body } = textChange(rows);
  // The last row compares the text when it changed.
  const serverRows = (change.text_changed ? rows.slice(0, -1) : rows).filter(
    (row) =>
      !markedRevision(row).marked &&
      !saidRow.test(row) &&
      (entry || !row.startsWith("Removes ")),
  );
  const showsNewText =
    !before || (change.text_changed && !body && !spacing.length);
  const act: ChangeAct = !before
    ? "new"
    : !entry
      ? "removal"
      : proposal.rule_change
        ? "rule"
        : parentPath(before.path) === parentPath(entry.path)
          ? "change"
          : "move";
  // Declining takes the actions away, so a proposal the page names hands focus to the pane's heading.
  const paneHeading = () =>
    root.current
      ?.closest("section:has([data-pane-heading])")
      ?.querySelector<HTMLElement>("[data-pane-heading]") ?? null;
  function close(next: RefObject<HTMLElement | null>) {
    setDeclining(false);
    requestAnimationFrame(() => next.current?.focus());
  }
  const evidence = (
    <div className={css.body}>
      <ChangeToDecide
        context={
          !around && (
            <>
              {actText(t, act)}
              {keepTogether(" · ")}
              {proposalAuthor(proposer)}
              {proposer.kind !== "person" && ` for ${proposer.for.name}`}
              {keepTogether(" · ")}
              <RelativeTime dateTime={proposer.at} />
            </>
          )
        }
        notices={
          line ? (
            <Notice tone={outdated ? "warning" : "info"}>{line}</Notice>
          ) : (
            proposal.out_of_date && (
              <Notice tone="warning">
                Written for version {proposal.written_for}. The entry has
                changed.
              </Notice>
            )
          )
        }
        summary={before ? undefined : entry?.summary}
        why={
          proposal.rationale === around?.why
            ? undefined
            : (proposal.rationale ?? undefined)
        }
        facts={proposalFacts(proposal, {
          around,
          topLevel: topLevelText(t),
        })}
        details={
          <>
            <p className={css.muted} dir="auto">
              <ReviewLink {...context} url={proposal.entry.short_link}>
                {proposal.entry.key}
              </ReviewLink>
              {keepTogether(" · ")}
              <LtrValue>{proposal.entry.path}</LtrValue>
              {proposal.placement && keepTogether(` · ${proposal.placement}`)}
            </p>
            {proposal.written_for !== null && !proposal.out_of_date && (
              <p className={css.muted} dir="auto">
                {writtenForText(t, proposal.written_for)}
              </p>
            )}
            {proposal.similar && (
              <p className={css.muted}>
                {keepTogether(
                  `Similar entries · ${proposal.similar.join(" · ") || noneStated}`,
                )}
              </p>
            )}
            <section aria-label="Entry after approval" className={css.preview}>
              <Sub className={css.previewTitle}>Preview as approved</Sub>
              {entry ? (
                <>
                  <p className={css.muted}>
                    {keepTogether(
                      `${entry.path} · ${entry.rule ? "Rule" : "Reference"}`,
                    )}
                  </p>
                  <p>
                    <strong>{entry.name}</strong>
                  </p>
                  <p dir="auto">{entry.summary}</p>
                  {typeof entry.body === "string" ? (
                    <MarkdownView
                      markdown={entry.body}
                      entries={entries}
                      headingLevel={sub}
                      variant="compact"
                    />
                  ) : (
                    <LargeText what="This text" {...entry.body.too_large} />
                  )}
                  <Attached {...context} files={entry.files} />
                </>
              ) : (
                <p>Approval removes this entry.</p>
              )}
              {!!change.folder.length && (
                <>
                  <p className={css.muted}>Folder after approval</p>
                  <TextLines lines={change.folder} />
                </>
              )}
            </section>
          </>
        }
      >
        <Attached {...context} rows={serverRows} files={entry?.files ?? []} />
        {tooLarge && <LargeText what="The difference" {...tooLarge} />}
        {showsNewText &&
          entry &&
          (typeof entry.body === "string" ? (
            <MarkdownView
              markdown={entry.body}
              entries={entries}
              headingLevel={sub}
              topDepth="first"
              variant="compact"
            />
          ) : (
            <LargeText what="This text" {...entry.body.too_large} />
          ))}
        {tooLarge && !!proposal.previousBody && (
          <EvidenceSection
            {...section}
            label="Version in force when proposed"
            defaultOpen
          >
            <MarkdownView
              markdown={proposal.previousBody}
              entries={entries}
              headingLevel={sub}
              variant="compact"
            />
          </EvidenceSection>
        )}
        {!!spacing.length && <TextLines lines={spacing} />}
        {before && body && (
          <DiffView
            path=""
            title=""
            entries={entries}
            changes={[{ byline: null, body }]}
            surface="embedded"
            context={proposal.rule_change ? "full" : "folded"}
            header="legend"
            headingLevel={sub === 4 ? 3 : 2}
          />
        )}
      </ChangeToDecide>
      {declining && decline ? (
        <div inert={suspended}>
          <ReasonForm
            form={{
              label: "Why decline?",
              variant: "optional",
              options: declineKnowledge(t),
              duplicatePlaceholder: "Enter the entry key",
              submit: "Decline change",
            }}
            phone={phone}
            stacked={phone}
            size="compact"
            send={(reason, choice) => {
              decline(reason, {
                reasonChoice: choice.selectedId,
                reasonText: choice.text,
              });
              close(around?.named ? { current: paneHeading() } : heading);
            }}
            cancel={() => {
              close(declineButton);
            }}
          />
        </div>
      ) : (
        (approve || declines || takeBack) && (
          <div
            className={decisionCss.actions}
            data-stacked={phone || undefined}
            data-sticky={around ? true : undefined}
          >
            {approve && (
              <Button size={actionSize} onClick={approve} disabled={suspended}>
                Approve change
              </Button>
            )}
            {takeBack && (
              <TakeBack
                phone={phone}
                size={actionSize}
                disabled={suspended}
                onTakeBack={takeBack}
              />
            )}
            {declines && (
              <Button
                ref={declineButton}
                size={actionSize}
                disabled={suspended}
                onClick={() => {
                  if (proposer.kind === "lorebay") declines("");
                  else setDeclining(true);
                }}
              >
                {proposer.kind !== "lorebay"
                  ? "Decline…"
                  : outdated
                    ? "Dismiss"
                    : "Dismiss proposal"}
              </Button>
            )}
          </div>
        )
      )}
    </div>
  );
  if (around?.named)
    return (
      <div ref={root} className={css.proposal}>
        {evidence}
      </div>
    );
  return (
    <Disclosure defaultOpen className={css.proposal}>
      <Title className={css.title}>
        <DisclosureTrigger ref={heading} className={css.trigger}>
          <span className={css.sectionHead}>
            <span>{proposal.title}</span>
            {proposalStates[proposal.state] && (
              <span className={css.sectionMeta}>
                {proposalStates[proposal.state]}
              </span>
            )}
          </span>
        </DisclosureTrigger>
      </Title>
      <DisclosurePanel keepMounted className={css.panel}>
        {evidence}
      </DisclosurePanel>
    </Disclosure>
  );
}

type GoalRead = Extract<DecisionReview, { kind: "goal-terms" }>;
type TermText = GoalRead["terms"]["outcome"];
type TermValue = TermText | string | null;

export function TermWords({
  value,
  none,
}: {
  value: TermValue;
  none?: string;
}) {
  if (value === null) return <NoneStated words={none} />;
  if (typeof value === "string") return <bdi>{value}</bdi>;
  return value.parts.map((part, index) => (
    <span key={index}>
      {index > 0 && " "}
      {"quoted" in part ? (
        <>
          <q dir="auto">{part.quoted}</q>{" "}
          <bdi className={css.aside}>{part.by.name}</bdi>
        </>
      ) : (
        <>
          <span className={css.inferred} dir="auto">
            {part.inferred}
          </span>{" "}
          <span className={css.aside}>inferred</span>
        </>
      )}
    </span>
  ));
}

/** Keeps each part's author or "inferred" mark as emphasis, which a redline compares as one word. */
function termText(value: Exclude<TermValue, null>) {
  if (typeof value === "string") return value;
  return value.parts
    .map((part) =>
      "quoted" in part
        ? `“${part.quoted}” *(${part.by.name})*`
        : `${part.inferred} *(inferred)*`,
    )
    .join(" ");
}

/** A date as its month and day, with the year unless it and the date beside it are both in this one. */
function deadline(value: TermValue, beside: TermValue = value): TermValue {
  const now = new Date();
  const [day, other] = [value, beside].map((date) =>
    typeof date === "string" ? goalDate(date, now.getTime()) : undefined,
  );
  if (!day) return value;
  const thisYear = String(now.getUTCFullYear());
  return new Intl.DateTimeFormat("en-US", {
    month: "short",
    day: "numeric",
    year: [day, other ?? day].every((date) => date.startsWith(thisYear))
      ? undefined
      : "numeric",
    timeZone: "UTC",
  }).format(new Date(day));
}

function TermDifference({
  field,
  before,
  after,
  headingLevel,
}: {
  field: string;
  before: TermValue;
  after: TermValue;
  headingLevel: EvidenceHeadingLevel;
}) {
  const term = field.toLowerCase();
  const dated = term === "deadline";
  const none = term === "budget" ? noBudget : noneStated;
  const marked = before !== null &&
    after !== null &&
    (typeof before === "object" || typeof after === "object") && {
      before: termText(before),
      after: termText(after),
    };
  if (!marked || marked.before === marked.after)
    return (
      <>
        <TermWords
          value={dated ? deadline(before, after) : before}
          none={none}
        />
        <span aria-hidden="true">{keepTogether(" → ")}</span>
        <VisuallyHidden> becomes </VisuallyHidden>
        <TermWords
          value={dated ? deadline(after, before) : after}
          none={none}
        />
      </>
    );
  return (
    <DiffView
      path=""
      title=""
      changes={[{ byline: null, body: marked }]}
      surface="embedded"
      context="full"
      header="legend"
      headingLevel={headingLevel}
    />
  );
}

const cadences = {
  day: "Daily",
  daily: "Daily",
  week: "Weekly",
  weekly: "Weekly",
  two_weeks: "Every two weeks",
  month: "Monthly",
  monthly: "Monthly",
};

const noBudget = "No budget";

function budgetAmount(
  locale: string,
  { amount, unit }: { amount: number; unit: string },
) {
  return unit === "usd"
    ? money(locale, amount)
    : `${amount.toLocaleString("en-US")} ${unit}`;
}

const goalHealth = {
  on_track: "on",
  at_risk: "risk",
  off_track: "off",
  blocked_goal: "blocked",
  update_missing: "missing",
  proposed: "proposed",
} as const;
const checkWords = {
  passed: "Passed",
  failed: "Failed",
  claimed_pass: "Claimed pass",
  not_checked: "Not checked",
};
const checkStates: Record<
  Extract<
    DecisionReview,
    { kind: "goal" }
  >["change"]["preview"]["checks"][number]["state"],
  CheckPipState
> = {
  passed: "passed",
  failed: "failed",
  claimed_pass: "says",
  not_checked: "unchecked",
};

export function GoalProposal({
  review,
  showPreview = true,
  headingLevel = 3,
}: {
  headingLevel?: EvidenceHeadingLevel;
  review: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
  showPreview?: boolean;
}) {
  const locale = useLocale();
  const Title = headingTags[headingLevel];
  const Sub = headingTags[headingLevel === 2 ? 3 : 4];
  if (review.kind === "goal-terms") {
    const { terms, owner } = review;
    return (
      <section aria-label="Proposed goal terms" className={css.review}>
        <Title className={css.title}>
          {keepTogether(`Proposed terms · version ${String(terms.version)}`)}
        </Title>
        <DescriptionList
          className={css.facts}
          items={[
            { term: "Owner", description: owner.name },
            {
              term: "Budget",
              description: terms.budget ? (
                <>
                  {budgetAmount(locale, terms.budget)}
                  {terms.period && ` per ${terms.period.replaceAll("_", " ")}`}
                  <p>
                    <TermWords value={terms.budget.words} />
                  </p>
                </>
              ) : (
                <NoneStated words={noBudget} />
              ),
            },
            {
              term: "Ask before",
              description: terms.gates.length ? (
                <ul className={css.items} role="list">
                  {terms.gates.map((gate) => (
                    <li key={gate.id}>
                      <TermWords value={gate.wording} />
                      <p className={css.muted}>{gate.person.name} approves</p>
                    </li>
                  ))}
                </ul>
              ) : (
                <NoneStated />
              ),
            },
            {
              term: "Checks",
              description: (
                <ul className={css.items} role="list">
                  {terms.checks.map((check) => (
                    <li key={check.id} className={css.check}>
                      <span className={css.key}>{check.key}</span>
                      <span>
                        <TermWords value={check.wording} />
                      </span>
                      <p className={css.muted}>
                        Evidence:{" "}
                        {check.evidence_needed?.parts.length ? (
                          <TermWords value={check.evidence_needed} />
                        ) : (
                          "a link or a note"
                        )}
                      </p>
                    </li>
                  ))}
                </ul>
              ),
            },
            ...(terms.deadline
              ? [
                  {
                    term: "Deadline",
                    description: <TermWords value={deadline(terms.deadline)} />,
                  },
                ]
              : []),
            {
              term: terms.period ? "Period" : "Cadence",
              description: cadences[terms.period ?? terms.cadence],
            },
            {
              term: "Outcome",
              description: <TermWords value={terms.outcome} />,
            },
            {
              term: "Constraints",
              description: <TermWords value={terms.constraints} />,
            },
          ]}
        />
      </section>
    );
  }
  const { change } = review;
  const { agent, for: person, at } = change.proposed_by;
  return (
    <section aria-label="Proposed goal change" className={css.review}>
      <Title className={css.title}>
        {keepTogether(`${change.title} · version ${String(change.version)}`)}
      </Title>
      <ProposedBy
        author={<AgentAuthor name={agent.name} tool={agent.vendor.name} />}
        person={person.name}
        at={at}
      />
      <p>
        {keepTogether(`${agent.name}’s rationale · `)}
        <q>{change.rationale}</q>
      </p>
      <dl className={css.changes}>
        {change.fields.map((field, index) => (
          <div key={index}>
            <dt>
              {field.field}{" "}
              {field.tag && (
                <span className={css.aside}>{keepTogether(field.tag)}</span>
              )}
            </dt>
            <dd>
              <TermDifference
                field={field.field}
                before={field.before}
                after={field.after}
                headingLevel={headingLevel}
              />
            </dd>
          </div>
        ))}
      </dl>
      {!!change.effects.length && <TextLines lines={change.effects} />}
      {showPreview && (
        <>
          <Sub className={css.title}>After approval</Sub>
          <p className={css.after}>
            {change.preview.health && (
              <StatusLabel
                object="goal"
                state={goalHealth[change.preview.health]}
              />
            )}
            <span className={css.muted}>{change.preview.reason}</span>
          </p>
          <ul className={css.pips} role="list">
            {change.preview.checks.map(({ key, state }) => (
              <li key={key}>
                <CheckPip state={checkStates[state]} aria-hidden="true" /> {key}{" "}
                <span className={css.muted}>{checkWords[state]}</span>
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

export function SelectedReview({
  request,
  navigation,
  phone,
  knowledge,
  knowledgeSuspended,
  headShown,
}: {
  request: Request;
  navigation: RouteNavigation;
  phone: boolean;
  knowledge?: KnowledgeReviewActions;
  knowledgeSuspended?: boolean;
  /** The pane above already gives the request's space, asker, question and why. */
  headShown?: boolean;
}) {
  const review = request.review;
  const context = { navigation, spaceId: request.target.spaceId };
  if (request.reviewError)
    return <Notice tone="warning">{request.reviewError}</Notice>;
  if (!review) return null;
  switch (review.kind) {
    case "result":
      return <ResultReview {...context} phone={phone} review={review} />;
    case "goal":
    case "goal-terms":
      return <GoalProposal review={review} />;
    case "knowledge":
      return review.proposals.map((proposal) => (
        <KnowledgeProposal
          key={`${proposal.id}:${proposal.change.hash}`}
          {...context}
          phone={phone}
          proposal={proposal}
          entries={review.entries ?? request.knowledgeEntries}
          around={
            headShown
              ? { why: request.why, named: review.proposals.length === 1 }
              : undefined
          }
          approve={knowledge?.approve(proposal.id)}
          decline={knowledge?.decline(proposal.id)}
          takeBack={knowledge?.takeBack?.(proposal.id)}
          suspended={knowledgeSuspended}
        />
      ));
  }
}

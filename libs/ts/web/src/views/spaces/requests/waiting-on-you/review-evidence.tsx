"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { isTextRead, ReadFirstButton, TextEnd } from "@lorebay/ui/read-first";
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
import { FactList, type Fact } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { DotValues, LtrValue } from "@lorebay/ui/ltr-value";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { Notice } from "@lorebay/ui/notice";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { SheetBand } from "@lorebay/ui/sheet-band";
import { ChangedValue } from "@lorebay/ui/stat-figure";
import { StatusLabel } from "@lorebay/ui/status-label";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useFormats, type Formats } from "@lorebay/ui/format";
import { useRef, useState, type ReactNode, type RefObject } from "react";

import type {
  DecisionReview,
  KnowledgeReview,
  ReviewEvidence,
} from "../../../../api/decision-review";
import type { RouteNavigation } from "../../../../shell/route-navigation";
import type { DecisionDetails, Request } from "../request";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { goalDate, money } from "../../goals/goal-page/goal-model";
import {
  deriveFolderName,
  folderPathLabel,
} from "../../knowledge/library/model";
import {
  actInText,
  actText,
  ChangeToDecide,
  sheetDetailLabels,
  topLevelText,
  writtenForText,
  type ChangeAct,
  type ChangeFacts,
} from "../../knowledge/review/change-to-decide";
import {
  FileChange,
  FileLink,
  ReviewLink,
} from "../../knowledge/review/changed-files";
import { TakeBack } from "../../knowledge/review/review-change-actions";
import { redoLine } from "../../knowledge/review/review-model";
import { ActionRow } from "./action-row";
import { declineKnowledge, emptyReason, ReasonForm } from "./decision-reason";

import { keepTogether } from "../../space-words";
import {
  foldedDifference,
  markedRevision,
  textChange,
} from "./marked-difference";
import { proposalReadKey } from "../read-first-keys";
import type { ProposalNotMeControl } from "../../../../api/proposal-decision";
import { ProposalDecisionReceipt } from "../proposal-decision-receipt";
import { useNotMeMessages } from "../take-back-dialog";
import type { useHeldRequest } from "../use-held";
import { usePressHold } from "../use-press-hold";
import css from "./review-evidence.module.css";

type ReviewNavigation = { navigation: RouteNavigation; spaceId: string };
/** Level of the evidence's own heading; its sub-headings sit one below. */
export type EvidenceHeadingLevel = 2 | 3;
const headingTags = { 2: "h2", 3: "h3", 4: "h4" } as const;
export type KnowledgeDeclineDrafts = {
  get: (id: string, hash: string) => ReasonFieldValue;
  set: (
    id: string,
    hash: string,
    value: ReasonFieldValue,
    title: string,
  ) => void;
  clear: (id: string, hash: string) => void;
  /** Sent words stay until recorded, so the form shows them again if they weren't. */
  keeps?: boolean;
  /** Sent words that may still be recorded can't be called unsent. */
  pending?: (id: string) => boolean;
};

/** One request's decline reasons, by proposal, as a host keeps them past the detail. */
export type DeclineReasons = {
  entries: readonly {
    proposalId: string;
    title: string;
    value: ReasonFieldValue;
    /** Sent, with its send or retry still open. */
    pending?: boolean;
  }[];
  set: (proposalId: string, value: ReasonFieldValue, title: string) => void;
  clear: (proposalId: string) => void;
};

export type KnowledgeReviewActions = {
  approve: (id: string) => (() => void) | undefined;
  decline: (
    id: string,
  ) =>
    | ((reason: string, fields?: DecisionDetails) => void)
    | ((reason: string, fields?: DecisionDetails) => Promise<boolean>)
    | undefined;
  canBatchDecline?: (id: string) => boolean;
  /** Set where the reader may take the change back. */
  takeBack?: (id: string) => (() => Promise<GoalDecisionResult>) | undefined;
};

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

function TextLines({
  lines,
  reading,
}: {
  lines: readonly string[];
  reading?: boolean;
}) {
  return (
    <ul
      className={reading ? [css.lines, css.readingLines].join(" ") : css.lines}
      role="list"
    >
      {lines.map((line, index) => (
        <li key={index} dir={reading ? "auto" : undefined}>
          {line}
        </li>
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
const isOutcomeCode = (outcome: string) =>
  outcome === "pass" || outcome === "fail" || outcome === "not_run";
const relatedReviews = {
  unreviewed: "to-review",
  accepted: "accepted",
  changes_requested: "returned",
  declined: "declined",
} as const;

function NoneStated({ words }: { words?: string }) {
  const t = useTranslations();
  return (
    <span className={css.muted}>
      {words ?? t("web.requestReview.evidence.noneStated")}
    </span>
  );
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
  const t = useTranslations();
  const outcomes = newestFirst(item.outcomes);
  const deciding = decidingOutcome(item);
  const failed = item.state === "failed";
  const finding = failed ? (
    deciding ? (
      <>
        {t.rich("web.requestReview.evidence.failureReportedBy", {
          name: deciding.by.name,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })}
        {deciding.note && (
          <>
            {keepTogether(" · ")}
            <bdi>{deciding.note}</bdi>
          </>
        )}
      </>
    ) : undefined
  ) : (
    deciding?.by.id !== agent.id && deciding?.by.name
  );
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
      {finding && <p className={css.muted}>{finding}</p>}
      {failed && deciding?.evidence && (
        <Evidence {...context} fact={deciding.evidence} />
      )}
      {claims && (
        <p className={css.muted}>
          {!item.outcome || isOutcomeCode(item.outcome)
            ? t.rich("web.requestReview.evidence.agentOutcome", {
                agent: agent.name,
                outcome: item.outcome || "none",
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })
            : t.rich("web.requestReview.evidence.agentSays", {
                agent: agent.name,
                text: item.outcome,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
                q: (chunks) => <q dir="auto">{chunks}</q>,
              })}
        </p>
      )}
      {item.evidence && <Evidence {...context} fact={item.evidence} />}
      {checkpoint && <div>{checkpoint}</div>}
      {!!outcomes.length && (
        <Disclosure>
          <DisclosureTrigger variant="inline">
            {t("web.requestReview.evidence.outcomeCount", {
              count: outcomes.length,
            })}
          </DisclosureTrigger>
          <DisclosurePanel className={css.panel}>
            <ul
              role="list"
              className={css.outcomes}
              aria-label={t("web.requestReview.evidence.outcomesFor", {
                key: item.key,
              })}
            >
              {outcomes.map((outcome, index) => (
                <li key={index}>
                  <p>
                    {t.rich("web.requestReview.evidence.outcomeRow", {
                      name: outcome.by.name,
                      pass: outcome.pass ? "yes" : "no",
                      independent: outcome.independent ? "yes" : "no",
                      bdi: (chunks) => <bdi>{chunks}</bdi>,
                    })}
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
  label,
  sheet,
  textKey,
  ...context
}: ReviewNavigation & {
  headingLevel?: EvidenceHeadingLevel;
  /** Draws what is decided in a band, for a decision's own sheet. */
  sheet?: { why?: ReactNode };
  /** The region's accessible name; distinct when two reviews share a page. */
  label?: string;
  review: ResultRead;
  phone: boolean;
  textKey?: string;
  renderCheckpoint?: (checkpoint: string) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const noneStated = t("web.requestReview.evidence.noneStated");
  const { task } = review;
  const { result } = task;
  const Title = headingTags[headingLevel];
  const section = { heading: headingLevel === 2 ? "h3" : "h4" } as const;
  const withHidden = result.deliverables.filter(({ hidden }) => hidden.length);
  const failed = result.verified.filter(({ state }) => state === "failed");
  const count = (items: readonly unknown[]) =>
    items.length ? format.number(items.length) : noneStated;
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
      t("web.requestReview.evidence.checkedOfTotal", {
        checked: checkedCount,
        total: result.verified.length,
      })
    : noneStated;
  const testedHolds = result.verified.length
    ? t("web.requestReview.evidence.testedCount", {
        summary: checksWords,
        failed: failed.length,
      })
    : noneStated;
  const AskedHeading = section.heading;
  const nextStep = {
    term: t("web.requestReview.evidence.nextStep"),
    description: result.next || <NoneStated />,
  };
  const confidence = result.confidence && {
    term: t("web.requestReview.evidence.confidence"),
    description: t("web.requestReview.evidence.confidenceLevel", {
      level: result.confidence.level,
    }),
    reason: result.confidence.reason.trim()
      ? t.rich("web.requestReview.evidence.agentSays", {
          agent: task.agent.name,
          text: result.confidence.reason,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
          q: (chunks) => <q dir="auto">{chunks}</q>,
        })
      : undefined,
  };
  const decided = (
    <>
      <Title className={css.title}>
        {t("web.requestReview.evidence.resultVersion", {
          version: result.version,
        })}
      </Title>
      <p>{result.headline}</p>
      {asked.length > 0 && (
        <div className={css.asked}>
          <AskedHeading className={css.askedTitle}>
            {t("web.requestReview.evidence.asked")}
          </AskedHeading>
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
                  <strong>
                    {t("web.requestReview.evidence.agentAsks", {
                      agent: `\u2068${task.agent.name}\u2069`,
                    })}
                  </strong>
                  <q>{text}</q>
                </div>
              </li>
            ))}
          </ul>
          <div className={css.askedChecks}>
            <span>{t("web.requestReview.evidence.tested")}</span>
            {pipsStates.length > 0 && (
              <CheckPipsTrack variant="task" states={pipsStates} />
            )}
            {pipsStates.length > 0 && <span aria-hidden="true">·</span>}
            <span>{checksWords}</span>
          </div>
        </div>
      )}
    </>
  );
  return (
    <section
      aria-label={label ?? t("web.requestReview.evidence.defaultLabel")}
      className={sheet ? [css.review, css.sheetReview].join(" ") : css.review}
    >
      {sheet ? (
        <>
          <SheetBand>{decided}</SheetBand>
          {sheet.why}
        </>
      ) : (
        decided
      )}
      <div className={css.sections}>
        <EvidenceSection
          {...section}
          label={t("web.requestReview.evidence.deliverables")}
          holds={
            withHidden.length
              ? keepTogether(
                  t("web.requestReview.evidence.deliverablesHidden", {
                    total: result.deliverables.length,
                    hidden: withHidden.length,
                  }),
                )
              : count(result.deliverables)
          }
        >
          {!!result.deliverables.length && (
            <ul className={css.items} role="list">
              {result.deliverables.map((file) => (
                <li key={file.id} className={css.item}>
                  <span className={css.itemName}>
                    <ReviewLink {...context} url={file.short_link}>
                      {file.name}
                    </ReviewLink>
                  </span>
                  <span className={[css.itemState, css.muted].join(" ")}>
                    {t("web.requestReview.evidence.fileRole", {
                      role: file.role,
                    })}
                  </span>
                  {file.cant_open_notice && (
                    <p className={css.muted}>{file.cant_open_notice}</p>
                  )}
                  {file.tombstone && (
                    <p className={css.muted}>{file.tombstone}</p>
                  )}
                  {!!file.hidden.length && (
                    <div>
                      <p className={css.muted}>
                        {t("web.requestReview.evidence.hiddenText")}
                      </p>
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
          label={t("web.requestReview.evidence.decisions")}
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
          label={t("web.requestReview.evidence.tested")}
          holds={failed.length ? keepTogether(testedHolds) : testedHolds}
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
          label={t("web.requestReview.evidence.reviewerNotes")}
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
        {sheet ? (
          <>
            <FactList
              variant="sheet"
              facts={[
                { label: nextStep.term, value: nextStep.description },
                ...(confidence
                  ? [
                      {
                        label: confidence.term,
                        value: confidence.description,
                      },
                    ]
                  : []),
              ]}
            />
            {confidence?.reason && (
              <p className={css.muted}>{confidence.reason}</p>
            )}
          </>
        ) : (
          <DescriptionList
            className={css.facts}
            items={[
              nextStep,
              ...(confidence
                ? [
                    {
                      term: confidence.term,
                      description: (
                        <>
                          {confidence.description}
                          {confidence.reason && (
                            <p className={css.muted}>{confidence.reason}</p>
                          )}
                        </>
                      ),
                    },
                  ]
                : []),
            ]}
          />
        )}
        <EvidenceSection
          {...section}
          label={t("web.requestReview.evidence.relatedTasks")}
          holds={count(task.related_tasks)}
        >
          {!!task.related_tasks.length && (
            <ul className={css.items} role="list">
              {task.related_tasks.map((entry) => (
                <li key={entry.task_id} className={css.item}>
                  <span className={css.itemName}>{entry.title}</span>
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
      {textKey && <TextEnd textKey={textKey} />}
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

function proposalAuthor(
  t: Translate,
  proposer: KnowledgeReview["proposed_by"],
) {
  if (proposer.kind === "lorebay") return t("brand");
  if (proposer.kind === "agent" && proposer.vendor)
    return <AgentAuthor name={proposer.name} tool={proposer.vendor.name} />;
  return <bdi>{proposer.name}</bdi>;
}

function ProposedBy({
  author,
  person,
  at,
}: {
  author: ReactNode;
  person: string;
  at: string;
}) {
  const t = useTranslations();
  return (
    <p className={css.muted}>
      {t.rich("web.requestReview.evidence.proposedBy", {
        person,
        author: () => author,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })}
      {keepTogether(" · ")}
      <RelativeTime dateTime={at} />
    </p>
  );
}

function LargeText({
  which,
  size,
  budget,
}: {
  which: "text" | "difference";
  size: number;
  budget: number;
}) {
  const t = useTranslations();
  return (
    <p className={css.muted}>
      {t(
        which === "difference"
          ? "web.requestReview.evidence.largeDifference"
          : "web.requestReview.evidence.largeBody",
        { size, budget },
      )}
    </p>
  );
}

type Proposal = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["proposals"][number];

// The lines above and the file rows say what these rows of Core's say; any other row is a server's own.
const saidRow =
  /^(Attaches |Creates |Moves .+ to |Name: |Removes |Summary: |(Becomes a|Takes off) Rule$)/u;

type EntryFiles = NonNullable<Proposal["change"]["entry"]>["files"];

/** File links, the files a change attaches and removes, then the server's other rows. */
function FileRows({
  rows = [],
  files = [],
  attached = [],
  removed = [],
  ...context
}: ReviewNavigation & {
  rows?: readonly string[];
  files?: EntryFiles;
  attached?: EntryFiles;
  removed?: EntryFiles;
}) {
  if (!files.length && !attached.length && !removed.length && !rows.length)
    return null;
  return (
    <ul className={css.lines} role="list">
      {files.map((file) => (
        <li key={file.id} dir="auto">
          <FileLink {...context} file={file} />
        </li>
      ))}
      {attached.map((file) => (
        <li key={file.id} dir="auto">
          <FileChange {...context} change="attaches" file={file} />
        </li>
      ))}
      {removed.map((file) => (
        <li key={file.id} dir="auto">
          <FileChange {...context} change="removes" file={file} />
        </li>
      ))}
      {rows.map((row) => (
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
  {
    around,
    sheet,
    topLevel,
    newRuleShown,
  }: {
    around?: { named?: boolean };
    sheet: boolean;
    topLevel: string;
    newRuleShown?: boolean;
  },
): ChangeFacts {
  const facts: ChangeFacts = {
    effects,
    removes: !entry,
    rule:
      entry?.rule && !before?.rule
        ? newRuleShown
          ? undefined
          : "becomes"
        : before?.rule && !entry?.rule
          ? "stops"
          : around && rule_change && (!sheet || entry?.rule)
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

/** Warning banner shown while a newer version of an open Knowledge change waits to be displayed. */
export function RevisedNotice({
  proposer,
  revised,
  titles,
  multiple,
  className,
  onShow,
}: {
  proposer: KnowledgeReview["proposed_by"];
  revised: { at?: string | null; show: () => void };
  titles?: string;
  multiple?: boolean;
  className?: string;
  onShow: () => void;
}) {
  const t = useTranslations();
  const byline = {
    name: () => (
      <bdi>{proposer.kind === "lorebay" ? t("brand") : proposer.name}</bdi>
    ),
    when: () =>
      revised.at && <RelativeTime dateTime={revised.at} variant="sentence" />,
  };
  return (
    <Notice
      className={className}
      tone="warning"
      role="status"
      action={{
        label: t("web.requestReview.evidence.showNewVersion"),
        onClick: onShow,
      }}
    >
      {multiple
        ? t("web.requestReview.evidence.batchRevised", { titles: titles ?? "" })
        : revised.at
          ? titles
            ? t.rich("web.requestReview.evidence.namedRevisedSince", {
                ...byline,
                title: titles,
              })
            : t.rich("web.requestReview.evidence.revisedSince", byline)
          : titles
            ? t("web.requestReview.evidence.namedEntryChanged", {
                title: titles,
              })
            : t("web.requestReview.evidence.entryChanged")}
    </Notice>
  );
}

export function KnowledgeProposal({
  proposal,
  proposalNotMe,
  entries,
  spaceName,
  phone,
  approve,
  decidable,
  decline,
  canDecline = false,
  takeBack,
  suspended: paused,
  revised,
  declineDrafts,
  handoff,
  around,
  sheet,
  ruleSheet,
  headingLevel = 3,
  ...context
}: ReviewNavigation & {
  /** Resolved space name shown in the sheet band's opening line. */
  spaceName?: string;
  /** Set where the page already gives the space and the asker: its why, and whether it names this proposal. */
  around?: { why?: string; named?: boolean };
  /** Draws the evidence on a decision's own sheet, around what that page adds. */
  sheet?: {
    why?: ReactNode;
    details?: ReactNode;
    detailRows?: readonly Fact[];
    notice?: ReactNode;
  };
  /** Approval-sheet metadata for streamlined Rule approval sheets (`listed` keeps title and full text visible even when ineligible). */
  ruleSheet?: {
    eligible: boolean;
    listed?: boolean;
    hideMeta?: boolean;
    heading?: ReactNode;
  };
  headingLevel?: EvidenceHeadingLevel;
  proposal: Proposal;
  proposalNotMe?: ProposalNotMeControl;
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
  phone: boolean;
  approve?: () => void;
  /** The changes listed with this one that can be decided: when one goes, the rest move up. */
  decidable?: string;
  decline?: ReturnType<KnowledgeReviewActions["decline"]>;
  /** Tells the outdated notice that the parent offers Decline without rendering a button here. */
  canDecline?: boolean;
  takeBack?: ReturnType<NonNullable<KnowledgeReviewActions["takeBack"]>>;
  suspended?: boolean;
  /** Set while a newer text waits for `show`; no `at` when the entry changed, not the proposer. */
  revised?: { at?: string | null; show: () => void };
  declineDrafts?: KnowledgeDeclineDrafts;
  handoff?: ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const suspended = paused || Boolean(revised);
  // A form that reopens on kept words must not take focus.
  const [declining, setDeclining] = useState<false | "asked" | "kept">(false);
  const [localDraft, setLocalDraft] = useState<ReasonFieldValue>(emptyReason);
  const declineDraft =
    declineDrafts?.get(proposal.id, proposal.change.hash) ?? localDraft;
  const setDeclineDraft = (value: ReasonFieldValue) => {
    if (declineDrafts)
      declineDrafts.set(
        proposal.id,
        proposal.change.hash,
        value,
        proposal.title,
      );
    else setLocalDraft(value);
  };
  const clearDeclineDraft = () => {
    if (declineDrafts) declineDrafts.clear(proposal.id, proposal.change.hash);
    else setLocalDraft(emptyReason);
  };
  const tooSoon = usePressHold(decidable ?? proposal.id);
  const heading = useRef<HTMLButtonElement>(null);
  const declineButton = useRef<HTMLButtonElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const { change, proposed_by: proposer, before } = proposal;
  const { entry } = change;
  const readKey = proposalReadKey(proposal);
  const notMeWords = useNotMeMessages();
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
  if (!declining && declines && declineDraft.text.trim()) setDeclining("kept");
  const line = !open
    ? undefined
    : proposal.unfit
      ? t("web.requestReview.evidence.unfit")
      : proposal.out_of_date && proposer.kind !== "lorebay"
        ? redoLine(t, proposal.mine, proposer.name, declinable, !!takeBack)
        : proposal.leftToAdmin
          ? t(
              byHand
                ? "web.requestReview.evidence.leftToAdminPerson"
                : "web.requestReview.evidence.leftToAdminAgent",
            )
          : proposal.unlisted === "rule"
            ? t("web.requests.whoDecides.rule")
            : proposal.unlisted && t("web.requests.whoDecides.viewer");
  const Title = headingTags[headingLevel];
  // Without a title of its own, the evidence's headings sit where the title would.
  const sub = around?.named ? headingLevel : headingLevel === 2 ? 3 : 4;
  const Sub = headingTags[sub];
  const section = { heading: sub === 4 ? "h4" : "h3" } as const;
  const tooLarge = Array.isArray(change.difference)
    ? undefined
    : change.difference.too_large;
  const rows = Array.isArray(change.difference) ? change.difference : [];
  const marked = textChange(rows);
  const after = entry === null ? "" : entry.body;
  const fullBody =
    before &&
    !tooLarge &&
    change.text_changed &&
    foldedDifference.test(rows.at(-1) ?? "") &&
    proposal.previousBody !== undefined &&
    typeof after === "string"
      ? { before: proposal.previousBody, after }
      : undefined;
  const body = fullBody ?? marked.body;
  const spacing = fullBody ? [] : marked.spacing;
  // The last row compares the text when it changed.
  const serverRows = (change.text_changed ? rows.slice(0, -1) : rows).filter(
    (row) => !markedRevision(row).marked && !saidRow.test(row),
  );
  const keptFiles = (entry?.files ?? []).filter(
    ({ id }) => !change.attached?.some((file) => file.id === id),
  );
  const eligibleRuleSheet = Boolean(sheet && ruleSheet?.eligible);
  const listedRuleSheet = Boolean(
    sheet && (ruleSheet?.eligible || ruleSheet?.listed),
  );
  // A move, rename or Rule-flag change can leave text_changed false, so the Rule sheet still shows entry.body.
  const showsNewText =
    !before ||
    (change.text_changed && !body && !spacing.length) ||
    (listedRuleSheet &&
      !body &&
      !spacing.length &&
      !tooLarge &&
      Boolean(entry));
  const removalText = !entry
    ? (proposal.previousBody ?? body?.before)
    : undefined;
  const showsRemovalBody =
    listedRuleSheet && !entry && !tooLarge && Boolean(removalText);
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
  const takenBack = proposal.takenBackBy
    ? notMeWords.takenBackBy(proposal.takenBackBy)
    : undefined;
  const state = (takenBack || proposal.state !== "open") && (
    <span className={css.sectionMeta}>
      <DotValues
        leads
        values={
          takenBack
            ? [takenBack]
            : [
                t("web.requestReview.evidence.proposalState", {
                  state: proposal.state,
                }),
                proposal.decidedBy,
                proposal.rejectReason,
              ]
        }
      />
    </span>
  );
  const isNewRule = !before && Boolean(entry?.rule);
  const kindLine =
    sheet && spaceName && !listedRuleSheet
      ? actInText(t, act, spaceName, { newRule: isNewRule })
      : undefined;
  const rawFacts = proposalFacts(proposal, {
    around,
    sheet: Boolean(sheet),
    topLevel: topLevelText(t),
    newRuleShown: Boolean(kindLine && isNewRule) || listedRuleSheet,
  });
  const folderDetail =
    proposal.placement ||
    (eligibleRuleSheet ? (rawFacts.movesTo ?? rawFacts.goesIn) : undefined);
  const movedEffects = eligibleRuleSheet ? (rawFacts.effects ?? []) : [];
  const facts: ChangeFacts = eligibleRuleSheet
    ? {
        ...rawFacts,
        goesIn: undefined,
        movesTo: undefined,
        effects: undefined,
        title: !before ? undefined : rawFacts.title,
        removes: false,
        rule:
          rawFacts.rule === "changes" || (!entry && rawFacts.rule === "stops")
            ? undefined
            : rawFacts.rule,
      }
    : listedRuleSheet
      ? {
          ...rawFacts,
          movesTo: folderDetail ? undefined : rawFacts.movesTo,
          title: !before ? undefined : rawFacts.title,
          removes: false,
          rule: !entry && rawFacts.rule === "stops" ? undefined : rawFacts.rule,
        }
      : rawFacts;
  const stackedRuleDiff = Boolean(listedRuleSheet && before && entry && body);
  const isRename = Boolean(before && entry && before.name !== entry.name);
  const ruleSheetHeading = listedRuleSheet
    ? (ruleSheet?.heading ??
      (!isRename && (entry?.name ?? before?.name) ? (
        <p dir="auto">
          <strong>{entry?.name ?? before?.name}</strong>
        </p>
      ) : undefined))
    : undefined;
  const sheetLabels = listedRuleSheet ? sheetDetailLabels(t) : undefined;
  const wholeTextOnCard =
    listedRuleSheet &&
    !tooLarge &&
    (showsRemovalBody ||
      stackedRuleDiff ||
      (showsNewText && (!entry || typeof entry.body === "string")));
  const summaryOnCard = Boolean(
    rawFacts.summary || (!before && !eligibleRuleSheet && entry?.summary),
  );
  const summaryInPreview = !wholeTextOnCard && Boolean(entry);
  const movedSummary =
    listedRuleSheet && !summaryOnCard && !summaryInPreview
      ? (entry?.summary ?? before?.summary)
      : undefined;
  const isMoved = Boolean(before && entry && before.path !== entry.path);
  const detailAddress = before
    ? proposal.entry.path
    : (entry?.path ?? proposal.entry.path);
  const sheetDetailRows: Fact[] = listedRuleSheet
    ? [
        ...(movedSummary
          ? [
              {
                id: "about",
                label: sheetLabels?.about ?? "",
                value: <span dir="auto">{movedSummary}</span>,
              },
            ]
          : []),
        ...(folderDetail
          ? [
              {
                id: "folder",
                label: sheetLabels?.folder ?? "",
                value: <span dir="auto">{folderDetail}</span>,
              },
            ]
          : []),
        ...(detailAddress && !isMoved
          ? [
              {
                id: "address",
                label: sheetLabels?.address ?? "",
                value: (
                  <ReviewLink {...context} url={proposal.entry.short_link}>
                    <LtrValue>{detailAddress}</LtrValue>
                  </ReviewLink>
                ),
              },
            ]
          : []),
        ...(movedEffects.length > 0
          ? [
              {
                id: "after-approval",
                label: sheetLabels?.afterApproval ?? "",
                value: <span dir="auto">{movedEffects.join(" ")}</span>,
              },
            ]
          : []),
        ...(proposal.similar?.length
          ? [
              {
                id: "similar",
                label: sheetLabels?.similar ?? "",
                value: (
                  <span dir="auto">{format.list(proposal.similar, "dot")}</span>
                ),
              },
            ]
          : []),
        ...(sheet?.detailRows ?? []),
      ]
    : [];
  const isRule = Boolean(proposal.rule_change || entry?.rule);
  const soleDecidable = !decidable || decidable === proposal.id;
  const revisedAt = proposal.revised_at;
  const revisedLabel =
    revisedAt &&
    t.rich("web.requestReview.evidence.revisedAt", {
      when: () => <RelativeTime dateTime={revisedAt} />,
    });
  const revisedNotice = revised && (
    <RevisedNotice
      proposer={proposer}
      revised={revised}
      className={css.revised}
      onShow={() => {
        const heading = paneHeading();
        revised.show();
        requestAnimationFrame(() => heading?.focus());
      }}
    />
  );
  const takeBackButton = takeBack && (
    <TakeBack
      phone={phone}
      size={phone && !handoff ? "touch" : "md"}
      quiet={Boolean(handoff)}
      disabled={suspended}
      onTakeBack={takeBack}
    />
  );
  const evidence = (
    <div className={sheet ? css.sheetBody : css.body}>
      {proposal.decision && !takenBack && (
        <ProposalDecisionReceipt
          decision={proposal.decision}
          proposalId={proposal.id}
          phone={phone}
          control={suspended ? undefined : proposalNotMe}
        />
      )}
      <ChangeToDecide
        kindLine={kindLine}
        ruleText={isRule}
        sheet={
          sheet
            ? {
                ...sheet,
                heading: ruleSheetHeading,
                stacked: stackedRuleDiff,
                quiet: listedRuleSheet,
                hideSummary: eligibleRuleSheet && !before,
                phone: listedRuleSheet ? phone : undefined,
                hideMeta: ruleSheet?.hideMeta,
                disclosureLabel: sheetLabels?.seeDetails,
                phoneLabel: sheetLabels?.whyAndDetails,
                details: listedRuleSheet ? (
                  <>
                    {sheetDetailRows.length > 0 && (
                      <FactList variant="sheet" facts={sheetDetailRows} />
                    )}
                    {sheet.details}
                  </>
                ) : (
                  sheet.details
                ),
              }
            : undefined
        }
        attachments={
          <FileRows
            {...context}
            rows={serverRows}
            attached={change.attached}
            removed={change.removed}
          />
        }
        end={<TextEnd textKey={readKey} />}
        context={
          !around ? (
            <>
              {actText(t, act)}
              {keepTogether(" · ")}
              {proposer.kind === "person"
                ? proposalAuthor(t, proposer)
                : t.rich("web.requestReview.evidence.authorFor", {
                    person: proposer.for.name,
                    author: () => proposalAuthor(t, proposer),
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })}
              {keepTogether(" · ")}
              <RelativeTime dateTime={proposer.at} />
              {revisedLabel && (
                <>
                  {keepTogether(" · ")}
                  {revisedLabel}
                </>
              )}
            </>
          ) : (
            revisedLabel || undefined
          )
        }
        notices={
          sheet?.notice ||
          proposal.edited ||
          line ||
          (proposal.out_of_date && proposal.written_for !== null) ? (
            <>
              {(sheet?.notice || proposal.edited) && (
                <Notice tone="info">
                  {sheet?.notice ?? t("web.requestReview.evidence.heldEdit")}
                </Notice>
              )}
              {line ? (
                <Notice tone={outdated ? "warning" : "info"}>{line}</Notice>
              ) : (
                proposal.out_of_date &&
                proposal.written_for !== null && (
                  <Notice tone="warning">
                    {t("web.requestReview.evidence.writtenForOutOfDate", {
                      version: proposal.written_for,
                    })}
                  </Notice>
                )
              )}
            </>
          ) : undefined
        }
        summary={before ? undefined : entry?.summary}
        why={
          proposal.rationale === around?.why
            ? undefined
            : (proposal.rationale ?? undefined)
        }
        facts={
          sheet
            ? withReplaced(
                proposal,
                facts,
                isMoved ? (
                  <ReviewLink {...context} url={proposal.entry.short_link}>
                    <LtrValue>{proposal.before?.path ?? ""}</LtrValue>
                  </ReviewLink>
                ) : undefined,
              )
            : facts
        }
        details={
          listedRuleSheet && wholeTextOnCard ? (
            keptFiles.length ? (
              <FileRows {...context} files={keptFiles} />
            ) : undefined
          ) : (
            <>
              {!listedRuleSheet && (
                <>
                  <p className={css.muted} dir="auto">
                    <ReviewLink {...context} url={proposal.entry.short_link}>
                      {proposal.entry.key}
                    </ReviewLink>
                    {!(sheet && isMoved) && (
                      <>
                        {keepTogether(" · ")}
                        <LtrValue>{proposal.entry.path}</LtrValue>
                      </>
                    )}
                    {proposal.placement &&
                      keepTogether(` · ${proposal.placement}`)}
                  </p>
                  {proposal.written_for !== null && !proposal.out_of_date && (
                    <p className={css.muted} dir="auto">
                      {writtenForText(t, proposal.written_for)}
                    </p>
                  )}
                  {proposal.similar && (
                    <p className={css.muted}>
                      {keepTogether(
                        t("web.requestReview.evidence.similarEntries", {
                          entries: proposal.similar.length
                            ? format.list(proposal.similar, "dot")
                            : t("web.requestReview.evidence.noneStated"),
                        }),
                      )}
                    </p>
                  )}
                </>
              )}
              <section
                aria-label={t("web.requestReview.evidence.entryAfterApproval")}
                className={css.preview}
              >
                <Sub className={css.previewTitle}>
                  {t("web.requestReview.evidence.previewAsApproved")}
                </Sub>
                {entry ? (
                  <>
                    <p className={css.muted}>
                      {keepTogether(
                        format.list(
                          [
                            entry.path,
                            t("web.requestReview.evidence.entryKind", {
                              rule: entry.rule ? "yes" : "no",
                            }),
                          ],
                          "dot",
                        ),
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
                        variant="review"
                      />
                    ) : (
                      <LargeText which="text" {...entry.body.too_large} />
                    )}
                    <FileRows {...context} files={entry.files} />
                  </>
                ) : (
                  <p>{t("web.requestReview.evidence.removesEntry")}</p>
                )}
                {!!change.folder.length && (
                  <>
                    <p className={css.muted}>
                      {t("web.requestReview.evidence.folderAfterApproval")}
                    </p>
                    <TextLines lines={change.folder} />
                  </>
                )}
              </section>
            </>
          )
        }
      >
        {tooLarge && <LargeText which="difference" {...tooLarge} />}
        {showsNewText &&
          entry &&
          (typeof entry.body === "string" ? (
            <MarkdownView
              markdown={entry.body}
              entries={entries}
              headingLevel={sub}
              topDepth="first"
              variant="review"
            />
          ) : (
            <LargeText which="text" {...entry.body.too_large} />
          ))}
        {showsRemovalBody && removalText && (
          <MarkdownView
            markdown={removalText}
            entries={entries}
            headingLevel={sub}
            topDepth="first"
            variant="review"
          />
        )}
        {tooLarge && !!proposal.previousBody && (
          <EvidenceSection
            {...section}
            label={t("web.requestReview.evidence.versionInForce")}
            defaultOpen
          >
            <MarkdownView
              markdown={proposal.previousBody}
              entries={entries}
              headingLevel={sub}
              variant="review"
            />
          </EvidenceSection>
        )}
        {!!spacing.length && <TextLines lines={spacing} />}
        {before && body && !(listedRuleSheet && !entry) && (
          <DiffView
            path=""
            title=""
            entries={entries}
            changes={[{ byline: null, body }]}
            layout={stackedRuleDiff ? "stacked" : "inline"}
            surface="embedded"
            context={proposal.rule_change ? "full" : "folded"}
            header="legend"
            headingLevel={sub === 2 ? 1 : sub === 3 ? 2 : 3}
          />
        )}
      </ChangeToDecide>
      {revisedNotice}
      {declining && declines ? (
        <div inert={suspended}>
          <ReasonForm
            form={{
              label: t("web.requestReview.evidence.whyDecline"),
              variant: "optional",
              options: declineKnowledge(t),
              duplicatePlaceholder: t(
                "web.requestReview.evidence.duplicatePlaceholder",
              ),
              submit: t("web.requestReview.evidence.declineChange"),
            }}
            phone={phone}
            stacked={phone}
            size="compact"
            draft={{
              value: declineDraft,
              focus: declining === "asked",
              onValueChange: setDeclineDraft,
            }}
            send={(reason, choice) => {
              const next = around?.named ? { current: paneHeading() } : heading;
              const fields = {
                reasonChoice: choice.selectedId,
                reasonText: choice.text,
              };
              // The request's page reports the record, so its form holds the reason until then.
              if (declineDrafts && !declineDrafts.keeps)
                declines(reason, {
                  ...fields,
                  onRecorded: () => {
                    clearDeclineDraft();
                    close(next);
                  },
                });
              else {
                if (!declineDrafts) clearDeclineDraft();
                declines(reason, fields);
                close(next);
              }
            }}
            cancel={() => {
              clearDeclineDraft();
              close(declineButton);
            }}
          />
        </div>
      ) : !declines &&
        declineDraft.text.trim() &&
        !declineDrafts?.pending?.(proposal.id) ? (
        <UnsentWords
          title={proposal.title}
          words={declineDraft.text}
          phone={phone}
          onDismiss={() => {
            clearDeclineDraft();
            setDeclining(false);
          }}
        />
      ) : (
        (approve || declines || takeBack) && (
          <ActionRow sticky={Boolean(around && around.named !== false)}>
            {handoff}
            {approve && (
              <ReadFirstButton
                textKey={readKey}
                variant={soleDecidable ? "primary" : "secondary"}
                data-dialog-submit=""
                onClick={(event) => {
                  if (!isTextRead(readKey) || tooSoon(event.detail > 0)) return;
                  approve();
                }}
                disabled={suspended}
              >
                {t("web.requestReview.evidence.approveChange")}
              </ReadFirstButton>
            )}
            {!handoff && takeBackButton}
            {declines && (
              <Button
                ref={declineButton}
                variant="secondary"
                disabled={suspended}
                onClick={(event) => {
                  if (proposer.kind !== "lorebay") setDeclining("asked");
                  else if (!tooSoon(event.detail > 0)) declines("");
                }}
              >
                {proposer.kind !== "lorebay"
                  ? t("web.requestReview.evidence.declineEllipsis")
                  : t("web.requestReview.evidence.dismiss", {
                      outdated: outdated ? "yes" : "no",
                    })}
              </Button>
            )}
            {handoff && takeBackButton}
          </ActionRow>
        )
      )}
    </div>
  );
  if (around?.named)
    return (
      <div
        ref={root}
        className={css.proposal}
        data-change={proposal.id}
        tabIndex={-1}
      >
        {takenBack && <p className={css.muted}>{takenBack}</p>}
        {evidence}
      </div>
    );
  return (
    <Disclosure
      defaultOpen
      className={css.proposal}
      data-change={proposal.id}
      tabIndex={-1}
    >
      <Title className={css.title}>
        <DisclosureTrigger
          ref={heading}
          className={css.trigger}
          data-change-trigger=""
        >
          <span className={css.sectionHead}>
            <span>{proposal.title}</span>
            {state}
          </span>
        </DisclosureTrigger>
      </Title>
      <DisclosurePanel keepMounted className={css.panel}>
        {evidence}
      </DisclosurePanel>
    </Disclosure>
  );
}

/** A sheet shows both sides of a new name or address, not only where it lands. */
function withReplaced(
  { before, change: { entry } }: Proposal,
  facts: ChangeFacts,
  addressHref?: ReactNode,
): ChangeFacts {
  if (!before || !entry) return facts;
  const moved = before.path !== entry.path;
  return {
    ...facts,
    address: moved ? entry.path : undefined,
    was: {
      title: before.name === entry.name ? undefined : before.name,
      address: moved ? before.path : undefined,
      addressHref: moved ? addressHref : undefined,
    },
  };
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
  const t = useTranslations();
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
          <span className={css.aside}>
            {t("web.requestReview.evidence.inferred")}
          </span>
        </>
      )}
    </span>
  ));
}

/** Keeps each part's author or "inferred" mark as emphasis, which a redline compares as one word. */
function termText(t: Translate, value: Exclude<TermValue, null>) {
  if (typeof value === "string") return value;
  const inferred = t("web.requestReview.evidence.inferred");
  return value.parts
    .map((part) =>
      "quoted" in part
        ? `“${part.quoted}” *(${part.by.name})*`
        : `${part.inferred} *(${inferred})*`,
    )
    .join(" ");
}

/** A date as its month and day, with the year unless it and the date beside it are both in this one. */
function deadline(
  format: Formats,
  value: TermValue,
  beside: TermValue = value,
): TermValue {
  const now = new Date();
  const [day, other] = [value, beside].map((date) =>
    typeof date === "string" ? goalDate(date, now.getTime()) : undefined,
  );
  if (!day) return value;
  const thisYear = String(now.getUTCFullYear());
  return format.dateTime(day, {
    month: "short",
    day: "numeric",
    year: [day, other ?? day].every((date) => date.startsWith(thisYear))
      ? undefined
      : "numeric",
    timeZone: "UTC",
  });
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
  const t = useTranslations();
  const format = useFormats();
  const term = field.toLowerCase();
  const dated = term === "deadline";
  const none =
    term === "budget"
      ? t("web.requestReview.evidence.goal.noBudget")
      : t("web.requestReview.evidence.noneStated");
  const marked = before !== null &&
    after !== null &&
    (typeof before === "object" || typeof after === "object") && {
      before: termText(t, before),
      after: termText(t, after),
    };
  if (!marked || marked.before === marked.after) {
    if (dated) {
      const fromVal = deadline(format, before, after);
      const toVal = deadline(format, after, before);
      const fromText =
        typeof fromVal === "string"
          ? fromVal
          : typeof before === "string"
            ? before
            : none;
      const toText =
        typeof toVal === "string"
          ? toVal
          : typeof after === "string"
            ? after
            : none;
      return <ChangedValue from={fromText} to={toText} />;
    }
    return (
      <>
        <TermWords value={before} none={none} />
        <span aria-hidden="true">{keepTogether(" → ")}</span>
        <VisuallyHidden>
          {t("web.requestReview.evidence.goal.becomes")}
        </VisuallyHidden>
        <TermWords value={after} none={none} />
      </>
    );
  }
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

function figure(format: Formats, value: number) {
  return format.number(value, { maximumSignificantDigits: 15 });
}

function budgetAmount(
  locale: string,
  format: Formats,
  { amount, unit }: { amount: number; unit: string },
) {
  return unit === "usd"
    ? money(locale, amount)
    : `${format.number(amount)} ${unit}`;
}

const goalHealth = {
  on_track: "on",
  at_risk: "risk",
  off_track: "off",
  blocked_goal: "blocked",
  update_missing: "missing",
  proposed: "proposed",
} as const;
const checkStates: Record<
  NonNullable<
    Extract<DecisionReview, { kind: "goal" }>["change"]["preview"]
  >["checks"][number]["state"],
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
  sheet,
  approved = false,
  handoffAvailable = false,
  proposalVersion,
}: {
  /** Heads terms that are already approved. */
  approved?: boolean;
  headingLevel?: EvidenceHeadingLevel;
  /** Draws the changed fields in a band, for a decision's own sheet. */
  sheet?: { why?: ReactNode; claim?: string };
  review: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
  showPreview?: boolean;
  /** Mentions the step-up page only when the link can open it. */
  handoffAvailable?: boolean;
  /** Overrides terms.version when a revised goal proposal keeps terms v1+. */
  proposalVersion?: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  const locale = useLocale();
  const Title = headingTags[headingLevel];
  const Sub = headingTags[headingLevel === 2 ? 3 : 4];
  if (review.kind === "goal-terms") {
    const { terms, owner } = review;
    const shownVersion = proposalVersion ?? terms.version;
    return (
      <section
        aria-label={t(
          approved
            ? "web.requestReview.evidence.goal.approvedTermsLabel"
            : "web.requestReview.evidence.goal.termsLabel",
        )}
        className={css.review}
      >
        <Title className={css.title}>
          {keepTogether(
            t(
              approved
                ? "web.requestReview.evidence.goal.approvedTermsTitle"
                : "web.requestReview.evidence.goal.termsTitle",
              {
                version: shownVersion,
                showVersion: shownVersion >= 2 ? "yes" : "no",
              },
            ),
          )}
        </Title>
        <DescriptionList
          className={css.facts}
          items={[
            {
              term: t("web.requestReview.evidence.goal.owner"),
              description: owner.name,
            },
            {
              term: t("web.requestReview.evidence.goal.budget"),
              description: terms.budget ? (
                <>
                  {terms.period
                    ? t("web.requestReview.evidence.goal.budgetPer", {
                        amount: budgetAmount(locale, format, terms.budget),
                        period: terms.period,
                      })
                    : budgetAmount(locale, format, terms.budget)}
                  <p>
                    <TermWords value={terms.budget.words} />
                  </p>
                </>
              ) : (
                <NoneStated
                  words={t("web.requestReview.evidence.goal.noBudget")}
                />
              ),
            },
            {
              term: t("web.requestReview.evidence.goal.askBefore"),
              description: terms.gates.length ? (
                <ul className={css.items} role="list">
                  {terms.gates.map((gate) => (
                    <li key={gate.id}>
                      <TermWords value={gate.wording} />
                      <p className={css.muted}>
                        {t("web.requestReview.evidence.goal.approves", {
                          name: `\u2068${gate.person.name}\u2069`,
                        })}
                      </p>
                    </li>
                  ))}
                </ul>
              ) : (
                <NoneStated />
              ),
            },
            {
              term: t("web.requestReview.evidence.goal.checks"),
              description: (
                <ul className={css.items} role="list">
                  {terms.checks.map((check) => (
                    <li key={check.id} className={css.check}>
                      <span className={css.key}>{check.key}</span>
                      <span>
                        <TermWords value={check.wording} />
                      </span>
                      {check.target && (
                        <p className={css.muted}>
                          {t("web.requestReview.evidence.goal.target", {
                            name: `\u2068${check.target.name}\u2069`,
                            direction: check.target.direction,
                            target: figure(format, check.target.target),
                            baseline: figure(format, check.target.baseline),
                            unit: `\u2068${check.target.unit}\u2069`,
                          })}
                        </p>
                      )}
                      {check.decider && (
                        <p className={css.muted}>
                          {check.decider.in_place?.words ??
                            t("web.requestReview.evidence.goal.decides", {
                              name: `\u2068${check.decider.name}\u2069`,
                            })}
                        </p>
                      )}
                      <p className={css.muted}>
                        {check.evidence_needed?.parts.length
                          ? t.rich("web.requestReview.evidence.goal.evidence", {
                              value: () => (
                                <TermWords value={check.evidence_needed} />
                              ),
                            })
                          : t(
                              "web.requestReview.evidence.goal.evidenceDefault",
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
                    term: t("web.requestReview.evidence.goal.deadline"),
                    description: (
                      <TermWords value={deadline(format, terms.deadline)} />
                    ),
                  },
                ]
              : []),
            {
              term: terms.period
                ? t("web.requestReview.evidence.goal.period")
                : t("web.requestReview.evidence.goal.cadenceLabel"),
              description: t("web.requestReview.evidence.goal.cadence", {
                value: terms.period ?? terms.cadence,
              }),
            },
            {
              term: t("web.requestReview.evidence.goal.outcome"),
              description: <TermWords value={terms.outcome} />,
            },
            {
              term: t("web.requestReview.evidence.goal.constraints"),
              description: <TermWords value={terms.constraints} />,
            },
          ]}
        />
      </section>
    );
  }
  const { change } = review;
  const proposer = change.proposed_by;
  const structuredFields =
    "fields" in change && Array.isArray(change.fields) && change.fields.length
      ? change.fields
      : undefined;
  const serverLines = "difference" in change && !structuredFields;
  const head = (
    <>
      <Title className={css.title}>
        {keepTogether(
          serverLines
            ? t("web.requestReview.evidence.goal.changeLabel")
            : change.title,
        )}
      </Title>
      {proposer && (
        <ProposedBy
          author={
            proposer.agent.vendor &&
            proposer.agent.vendor.name !== proposer.agent.name ? (
              <AgentAuthor
                name={proposer.agent.name}
                tool={proposer.agent.vendor.name}
              />
            ) : (
              <bdi>{proposer.agent.name}</bdi>
            )
          }
          person={proposer.for.name}
          at={proposer.at}
        />
      )}
    </>
  );
  const rationale = (
    <p>
      {proposer ? (
        t.rich("web.requestReview.evidence.goal.rationale", {
          agent: proposer.agent.name,
          text: change.rationale,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
          q: (chunks) => <q dir="auto">{chunks}</q>,
        })
      ) : (
        <bdi>{change.rationale}</bdi>
      )}
    </p>
  );
  const fields = structuredFields ? (
    <dl className={css.changes}>
      {structuredFields.map((field, index) => (
        <div key={index}>
          <dt>
            {t("web.requestReview.evidence.goal.field", {
              name: field.field.toLowerCase(),
              raw: field.field,
            })}{" "}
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
  ) : (
    serverLines &&
    change.difference.length > 0 && (
      <TextLines lines={change.difference} reading />
    )
  );
  return (
    <section
      aria-label={t("web.requestReview.evidence.goal.changeLabel")}
      className={css.review}
    >
      {sheet ? (
        <>
          <SheetBand>
            {head}
            {serverLines &&
              !(proposer && sheet.claim !== undefined) &&
              rationale}
            {fields}
          </SheetBand>
          {!serverLines && change.rationale !== sheet.claim && rationale}
          {sheet.why}
        </>
      ) : (
        <>
          {head}
          {rationale}
          {fields}
        </>
      )}
      {!!change.effects.length && (
        <TextLines lines={change.effects} reading={serverLines} />
      )}
      {showPreview && change.preview && (
        <>
          <Sub className={css.title}>
            {t("web.requestReview.evidence.goal.afterApproval")}
          </Sub>
          <p className={css.after}>
            {change.preview.health && (
              <StatusLabel
                object="goal"
                state={goalHealth[change.preview.health]}
              />
            )}
            <span className={css.muted}>{change.preview.reason}</span>
          </p>
          {change.preview.checks.length > 0 && (
            <>
              <p className={css.muted}>
                {t("web.requestReview.evidence.goal.checksPassedCount", {
                  passed: format.number(
                    change.preview.checks.filter(
                      (check) => check.state === "passed",
                    ).length,
                  ),
                  total: format.number(change.preview.checks.length),
                  totalCount: change.preview.checks.length,
                })}
              </p>
              <Disclosure>
                <DisclosureTrigger variant="detail">
                  {t("web.requestReview.evidence.goal.seeDetails")}
                </DisclosureTrigger>
                <DisclosurePanel>
                  <ul className={css.pips} role="list">
                    {change.preview.checks.map((check) => {
                      const { key, state } = check;
                      return (
                        <li key={check.id ?? key}>
                          <CheckPip
                            state={checkStates[state]}
                            aria-hidden="true"
                          />{" "}
                          {key}{" "}
                          <span className={css.muted}>
                            {t("web.requestReview.evidence.goal.checkState", {
                              state,
                            })}
                          </span>
                        </li>
                      );
                    })}
                  </ul>
                </DisclosurePanel>
              </Disclosure>
            </>
          )}
        </>
      )}
      {sheet?.claim === undefined && serverLines && change.freshSignIn && (
        <Notice tone="warning">
          {t("web.requestReview.evidence.goal.freshSignIn", {
            handoff: handoffAvailable ? "yes" : "no",
            refusal: proposer ? "decline" : "dismiss",
          })}
        </Notice>
      )}
    </section>
  );
}

export function SelectedReview({
  request,
  headingLevel,
  navigation,
  phone,
  spaceName,
  knowledge,
  knowledgeSuspended,
  proposalNotMe,
  revised,
  declineDrafts,
  handoff,
  headShown,
  sheet,
}: {
  request: Request;
  headingLevel?: EvidenceHeadingLevel;
  navigation: RouteNavigation;
  phone: boolean;
  /** Resolved space name shown in the sheet band's opening line. */
  spaceName?: string;
  knowledge?: KnowledgeReviewActions;
  knowledgeSuspended?: boolean;
  proposalNotMe?: ProposalNotMeControl;
  revised?: ReturnType<typeof useHeldRequest>["revised"];
  declineDrafts?: KnowledgeDeclineDrafts;
  handoff?: ReactNode;
  /** The pane above already gives the request's space, asker, question and why. */
  headShown?: boolean;
  /** Bands what is decided on the request's sheet, with its why after the band. */
  sheet?: { why?: ReactNode };
}) {
  const review = request.review;
  const context = { navigation, spaceId: request.target.spaceId };
  if (request.reviewError)
    return (
      <>
        {sheet?.why}
        <Notice tone="warning">{request.reviewError}</Notice>
      </>
    );
  if (!review) return sheet?.why;
  switch (review.kind) {
    case "result":
      return (
        <ResultReview
          {...context}
          headingLevel={headingLevel}
          phone={phone}
          review={review}
          sheet={sheet}
        />
      );
    case "goal":
      return (
        <GoalProposal
          review={review}
          sheet={sheet}
          headingLevel={headingLevel}
          handoffAvailable={Boolean(request.stepUpHref)}
        />
      );
    case "goal-terms":
      return (
        <>
          {sheet?.why}
          <GoalProposal review={review} headingLevel={headingLevel} />
        </>
      );
    case "knowledge": {
      const decidable = review.proposals
        .filter(
          ({ id, state }) =>
            state === "open" &&
            (knowledge?.approve(id) || knowledge?.decline(id)),
        )
        .map(({ id }) => id)
        .join();
      const single = review.proposals.length === 1;
      const proposals = review.proposals.map((proposal) => (
        <KnowledgeProposal
          key={`${proposal.id}:${proposal.change.hash}`}
          {...context}
          headingLevel={headingLevel}
          spaceName={spaceName}
          phone={phone}
          proposal={proposal}
          proposalNotMe={proposalNotMe}
          entries={review.entries ?? request.knowledgeEntries}
          around={headShown ? { why: request.why, named: single } : undefined}
          sheet={sheet ? (single ? { why: sheet.why } : {}) : undefined}
          approve={knowledge?.approve(proposal.id)}
          decidable={decidable}
          decline={knowledge?.decline(proposal.id)}
          takeBack={knowledge?.takeBack?.(proposal.id)}
          revised={revised?.(proposal)}
          suspended={knowledgeSuspended}
          declineDrafts={declineDrafts}
          handoff={handoff}
        />
      ));
      return (
        <>
          {proposals}
          {!single && sheet?.why}
        </>
      );
    }
  }
}

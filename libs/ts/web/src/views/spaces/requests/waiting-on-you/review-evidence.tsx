"use client";

import { Button } from "@lorebay/ui/button";
import { CheckPip, type CheckPipState } from "@lorebay/ui/check-pips";
import { DescriptionList } from "@lorebay/ui/description-list";
import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Link } from "@lorebay/ui/link";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { Notice } from "@lorebay/ui/notice";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { StatusLabel } from "@lorebay/ui/status-label";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useContext, useState, type ReactNode } from "react";

import type {
  DecisionReview,
  KnowledgeReview,
} from "../../../../api/decision-review";
import type { ReviewEvidence } from "../../../../api/goal-confirmation";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type { DecisionDetails, Request } from "../request";
import { declineKnowledge, ReasonForm } from "./decision-reason";

import { keepTogether } from "../../space-words";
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
  return lines.length ? (
    <ul className={css.lines}>
      {lines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  ) : (
    <p>None stated.</p>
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
const fileRoles = { requested: "Requested", supporting: "Supporting" };
const noneStated = "None stated";

function NoneStated() {
  return <span className={css.muted}>{noneStated}</span>;
}

function newestFirst(outcomes: Verified["outcomes"]) {
  return [...outcomes].sort((a, b) => Date.parse(b.at) - Date.parse(a.at));
}

/** Whoever recorded the newest outcome that gives the item its state. */
function verifiedBy({ state, outcomes }: Verified) {
  if (state === "not_run") return undefined;
  return newestFirst(outcomes).find(({ independent, pass }) =>
    state === "failed" ? !pass : pass && independent === (state === "checked"),
  )?.by.name;
}

function VerifiedItem({
  item,
  checkpoint,
  ...context
}: ReviewNavigation & { item: Verified; checkpoint: ReactNode }) {
  const outcomes = newestFirst(item.outcomes);
  const line = [verifiedBy(item), item.outcome].filter(Boolean).join(" · ");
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
      {line && <p className={css.muted}>{keepTogether(line)}</p>}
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
                  {outcome.note && <p>{outcome.note}</p>}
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
  const hidden = result.deliverables.filter(({ hidden }) => hidden.length);
  const count = (items: readonly unknown[]) => items.length || noneStated;
  return (
    <section aria-label={label} className={css.review}>
      <Title className={css.title}>Result version {result.version}</Title>
      <p>{result.headline}</p>
      <div className={css.sections}>
        <EvidenceSection
          {...section}
          label="Deliverables"
          holds={
            hidden.length
              ? keepTogether(
                  `${String(result.deliverables.length)} · ${String(hidden.length)} with hidden text`,
                )
              : count(result.deliverables)
          }
        >
          {!!result.deliverables.length && (
            <ul className={css.items}>
              {result.deliverables.map((file) => (
                <li key={file.id} className={css.item}>
                  <span className={css.itemName}>
                    <span className={css.key}>{file.key}</span>{" "}
                    <ReviewLink {...context} url={file.short_link}>
                      {file.name}
                    </ReviewLink>
                  </span>
                  <span className={css.itemState}>{fileRoles[file.role]}</span>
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
            <ul className={css.items}>
              {result.decisions.map(({ text, checkpoint }, index) => (
                <li key={index}>
                  <p>{text}</p>
                  {renderCheckpoint?.(checkpoint)}
                </li>
              ))}
            </ul>
          )}
        </EvidenceSection>
        <EvidenceSection
          {...section}
          label="Tested"
          holds={result.verified.length ? task.verified_count : noneStated}
          defaultOpen={!phone}
        >
          {!!result.verified.length && (
            <ul className={css.items}>
              {result.verified.map((item) => (
                <VerifiedItem
                  key={item.key}
                  {...context}
                  item={item}
                  checkpoint={renderCheckpoint?.(item.checkpoint)}
                />
              ))}
            </ul>
          )}
        </EvidenceSection>
        <EvidenceSection
          {...section}
          label="Open notes"
          holds={count(result.open)}
        >
          {!!result.open.length && (
            <ul className={css.items}>
              {result.open.map(({ text, checkpoint, passage }, index) => (
                <li key={index}>
                  <p>{text}</p>
                  {passage && <Evidence {...context} fact={passage} />}
                  {renderCheckpoint?.(checkpoint)}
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
            {
              term: "Confidence",
              description: (
                <>
                  {confidenceLevels[result.confidence.level]}
                  {result.confidence.reason.trim() && (
                    <p className={css.muted}>
                      {task.agent.name} says <q>{result.confidence.reason}</q>
                    </p>
                  )}
                </>
              ),
            },
          ]}
        />
        <EvidenceSection
          {...section}
          label="Related tasks"
          holds={count(task.related_tasks)}
        >
          {!!task.related_tasks.length && (
            <ul className={css.items}>
              {task.related_tasks.map((entry) => (
                <li key={entry.id} className={css.item}>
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

function proposalAuthor(proposer: KnowledgeReview["proposed_by"]) {
  if (proposer.kind === "lorebay") return "Lorebay";
  return proposer.kind === "agent"
    ? `${proposer.name} (${proposer.vendor.name})`
    : proposer.name;
}

function LargeText({ size, budget }: { size: number; budget: number }) {
  return (
    <p>
      This text is {size.toLocaleString()} characters. The read can show up to{" "}
      {budget.toLocaleString()}.
    </p>
  );
}

export function KnowledgeProposal({
  proposal,
  phone,
  approve,
  decline,
  suspended,
  headingLevel = 4,
  ...context
}: ReviewNavigation & {
  /** Level of the proposal's headings, which have no title heading above them. */
  headingLevel?: 2 | 4;
  proposal: Extract<DecisionReview, { kind: "knowledge" }>["proposals"][number];
  phone: boolean;
  approve?: () => void;
  decline?: ReturnType<KnowledgeReviewActions["decline"]>;
  suspended?: boolean;
}) {
  const [declining, setDeclining] = useState(false);
  const { change, proposed_by: proposer } = proposal;
  const author = proposalAuthor(proposer);
  const Sub = headingTags[headingLevel];
  return (
    <details open className={decisionCss.reviewEvidence}>
      <summary>
        {proposal.title} · {proposal.viewed ? "Viewed" : "Not viewed"}
      </summary>
      <p>
        Proposed by {author} for {proposer.for.name} ·{" "}
        <time dateTime={proposer.at}>{proposer.at}</time>
      </p>
      {proposal.rationale && (
        <p>
          {author}’s rationale · <q>{proposal.rationale}</q>
        </p>
      )}
      {proposal.out_of_date && (
        <Notice tone="warning">
          Written for version {proposal.written_for}. The entry has changed.
        </Notice>
      )}
      {proposal.rule_change && <p>Rule change</p>}
      <p>{proposal.placement}</p>
      {proposal.state !== "open" && <p>{proposal.state}</p>}
      <ReviewLink {...context} url={proposal.entry.short_link}>
        {proposal.entry.key} · {proposal.entry.path}
      </ReviewLink>
      <Sub>Difference</Sub>
      {Array.isArray(change.difference) ? (
        <TextLines lines={change.difference} />
      ) : (
        <>
          <LargeText {...change.difference.too_large} />
          {proposal.previousBody !== undefined && (
            <>
              <Sub>Version in force when proposed</Sub>
              <MarkdownView
                markdown={proposal.previousBody}
                headingLevel={headingLevel}
                variant="compact"
              />
            </>
          )}
        </>
      )}
      {!!proposal.effects.length && <TextLines lines={proposal.effects} />}
      {proposal.similar && (
        <>
          <Sub>Similar entries</Sub>
          <TextLines lines={proposal.similar} />
        </>
      )}
      <Sub>Folder after approval</Sub>
      <TextLines lines={change.folder} />
      {change.entry ? (
        <section aria-label="Entry after approval">
          <Sub>{change.entry.name}</Sub>
          <p>
            {change.entry.path} · {change.entry.rule ? "Rule" : "Reference"}
          </p>
          <p>{change.entry.summary}</p>
          {typeof change.entry.body === "string" ? (
            <MarkdownView
              markdown={change.entry.body}
              headingLevel={headingLevel}
              variant="compact"
            />
          ) : (
            <LargeText {...change.entry.body.too_large} />
          )}
          {!!change.entry.files.length && (
            <ul>
              {change.entry.files.map((file) => (
                <li key={file.id}>
                  <ReviewLink {...context} url={file.short_link}>
                    {file.key} · {file.name}
                  </ReviewLink>
                </li>
              ))}
            </ul>
          )}
        </section>
      ) : (
        <p>Approval removes this entry.</p>
      )}
      {declining && decline ? (
        <div inert={suspended}>
          <ReasonForm
            form={{
              label: "Why decline?",
              variant: "optional",
              options: declineKnowledge,
              duplicatePlaceholder: "Enter the entry key",
              submit: "Decline change",
            }}
            phone={phone}
            size="compact"
            send={(reason, choice) => {
              decline(reason, {
                reasonChoice: choice.selectedId,
                reasonText: choice.text,
              });
              setDeclining(false);
            }}
            cancel={() => {
              setDeclining(false);
            }}
          />
        </div>
      ) : (
        <>
          {approve && (
            <Button size="sm" onClick={approve} disabled={suspended}>
              Approve change
            </Button>
          )}
          {decline && (
            <Button
              size="sm"
              disabled={suspended}
              onClick={() => {
                setDeclining(true);
              }}
            >
              Decline…
            </Button>
          )}
        </>
      )}
    </details>
  );
}

type GoalRead = Extract<DecisionReview, { kind: "goal-terms" }>;
type TermText = GoalRead["terms"]["outcome"];
type TermValue = TermText | string | null;
function TermWords({ value }: { value: TermValue }) {
  if (value === null) return "None stated.";
  if (typeof value === "string") return value;
  return value.parts.map((part, index) => (
    <span key={index}>
      {index > 0 && " "}
      {"quoted" in part ? (
        <>
          <q>{part.quoted}</q> · {part.by.name}
        </>
      ) : (
        <>{part.inferred} · Inferred</>
      )}
    </span>
  ));
}

function termText(value: TermValue) {
  if (typeof value === "string" || value === null) return value ?? "";
  return value.parts
    .map((part) => ("quoted" in part ? part.quoted : part.inferred))
    .join(" ");
}

function TermDifference({
  before,
  after,
  redline,
  headingLevel,
}: {
  before: TermValue;
  after: TermValue;
  redline: boolean;
  headingLevel: EvidenceHeadingLevel;
}) {
  const words = (
    <>
      <TermWords value={before} /> → <TermWords value={after} />
    </>
  );
  if (
    !redline ||
    ![before, after].some(
      (value) => value !== null && typeof value === "object",
    )
  )
    return words;
  const oldText = termText(before);
  const newText = termText(after);
  if (oldText === newText) return words;
  return (
    <DiffView
      path=""
      title=""
      changes={[{ byline: null, body: { before: oldText, after: newText } }]}
      notice={words}
      surface="embedded"
      context="full"
      header="legend"
      headingLevel={headingLevel}
    />
  );
}

export function GoalProposal({
  review,
  previewPips = false,
  showPreview = true,
  redline = false,
  headingLevel = 3,
}: {
  headingLevel?: EvidenceHeadingLevel;
  review: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
  previewPips?: boolean;
  showPreview?: boolean;
  redline?: boolean;
}) {
  const Title = headingTags[headingLevel];
  const Sub = headingTags[headingLevel === 2 ? 3 : 4];
  if (review.kind === "goal-terms") {
    const { terms, owner } = review;
    return (
      <section
        aria-label="Proposed goal terms"
        className={decisionCss.reviewEvidence}
      >
        <Title>Proposed terms · version {terms.version}</Title>
        <dl>
          <dt>Owner</dt>
          <dd>{owner.name}</dd>
          <dt>Budget</dt>
          <dd>
            {terms.budget ? (
              <>
                {terms.budget.amount} {terms.budget.unit}
                {terms.period && ` per ${terms.period}`} ·{" "}
                <TermWords value={terms.budget.words} />
              </>
            ) : (
              "None stated."
            )}
          </dd>
          <dt>Ask-first gates</dt>
          <dd>
            {terms.gates.length ? (
              <ul>
                {terms.gates.map((gate) => (
                  <li key={gate.id}>
                    <TermWords value={gate.wording} /> · {gate.person.name}
                  </li>
                ))}
              </ul>
            ) : (
              "None stated."
            )}
          </dd>
          <dt>Checks</dt>
          <dd>
            <ol>
              {terms.checks.map((check) => (
                <li key={check.id}>
                  <strong>{check.key}</strong> ·{" "}
                  <TermWords value={check.wording} /> · {check.evidence_needed}
                </li>
              ))}
            </ol>
          </dd>
          {terms.deadline && (
            <>
              <dt>Deadline</dt>
              <dd>{terms.deadline}</dd>
            </>
          )}
          {terms.period && (
            <>
              <dt>Period</dt>
              <dd>{terms.period.replaceAll("_", " ")}</dd>
            </>
          )}
          <dt>Cadence</dt>
          <dd>{terms.cadence.replaceAll("_", " ")}</dd>
          <dt>Outcome</dt>
          <dd>
            <TermWords value={terms.outcome} />
          </dd>
          <dt>Constraints</dt>
          <dd>
            <TermWords value={terms.constraints} />
          </dd>
        </dl>
      </section>
    );
  }
  const { change } = review;
  const { agent, for: person, at } = change.proposed_by;
  const checkStates: Record<
    (typeof change.preview.checks)[number]["state"],
    CheckPipState
  > = {
    passed: "passed",
    failed: "failed",
    claimed_pass: "says",
    not_checked: "unchecked",
  };
  return (
    <section
      aria-label="Proposed goal change"
      className={decisionCss.reviewEvidence}
    >
      <Title>
        {change.title} · version {change.version}
      </Title>
      <p>
        Proposed by {agent.name} ({agent.vendor.name}) for {person.name} ·{" "}
        <time dateTime={at}>{at}</time>
      </p>
      <p>
        {agent.name}’s rationale · <q>{change.rationale}</q>
      </p>
      <dl>
        {change.fields.map((field, index) => (
          <div key={index}>
            <dt>
              {field.field}
              {field.tag && <> · {field.tag}</>}
            </dt>
            <dd>
              <TermDifference
                before={field.before}
                after={field.after}
                redline={redline}
                headingLevel={headingLevel}
              />
            </dd>
          </div>
        ))}
      </dl>
      {!!change.effects.length && <TextLines lines={change.effects} />}
      {showPreview && (
        <>
          <Sub>After approval</Sub>
          <p>
            {[
              change.preview.health?.replaceAll("_", " "),
              change.preview.reason,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
          <ul>
            {change.preview.checks.map(({ key, state }) => (
              <li key={key}>
                {previewPips && <CheckPip state={checkStates[state]} />} {key} ·{" "}
                {state.replaceAll("_", " ")}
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
}: {
  request: Request;
  navigation: RouteNavigation;
  phone: boolean;
  knowledge?: KnowledgeReviewActions;
  knowledgeSuspended?: boolean;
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
          approve={knowledge?.approve(proposal.id)}
          decline={knowledge?.decline(proposal.id)}
          suspended={knowledgeSuspended}
        />
      ));
  }
}

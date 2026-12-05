"use client";

import { CheckPip, type CheckPipState } from "@lorebay/ui/check-pips";
import { Button } from "@lorebay/ui/button";
import { DiffView } from "@lorebay/ui/diff-view";
import { Link } from "@lorebay/ui/link";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { Notice } from "@lorebay/ui/notice";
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

import css from "./decision-view.module.css";

type ReviewNavigation = { navigation: RouteNavigation; spaceId: string };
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
    <>
      <ReviewLink {...context} url={fact.href}>
        {fact.label}
      </ReviewLink>
      {fact.attached && <> · {fact.attached}</>}
    </>
  );
}

function TextLines({ lines }: { lines: readonly string[] }) {
  return lines.length ? (
    <ul>
      {lines.map((line, index) => (
        <li key={index}>{line}</li>
      ))}
    </ul>
  ) : (
    <p>None stated.</p>
  );
}

const resultReviewWords = {
  unreviewed: "To review",
  accepted: "Accepted",
  changes_requested: "Returned",
  declined: "Declined",
};

export function ResultReview({
  review,
  verifiedStamp,
  renderCheckpoint,
  ...context
}: ReviewNavigation & {
  review: Extract<DecisionReview, { kind: "result" }>;
  verifiedStamp?: (
    state: Extract<
      DecisionReview,
      { kind: "result" }
    >["task"]["result"]["verified"][number]["state"],
  ) => ReactNode;
  renderCheckpoint?: (checkpoint: string) => ReactNode;
}) {
  const { task } = review;
  const { result } = task;
  const checkpointLabel = (checkpoint: string) =>
    renderCheckpoint?.(checkpoint) ?? <small>Checkpoint {checkpoint}</small>;
  return (
    <section aria-label="Result review" className={css.reviewEvidence}>
      <h3>Result version {result.version}</h3>
      <p>{result.headline}</p>
      <details>
        <summary>Deliverables</summary>
        {result.deliverables.length ? (
          <ul>
            {result.deliverables.map((file) => (
              <li key={file.id}>
                <ReviewLink {...context} url={file.short_link}>
                  {file.key} · {file.name}
                </ReviewLink>
                <span> · {file.role}</span>
                {!!file.hidden.length && <TextLines lines={file.hidden} />}
              </li>
            ))}
          </ul>
        ) : (
          <p>None stated.</p>
        )}
      </details>
      <details>
        <summary>Decisions</summary>
        {result.decisions.length ? (
          <ol>
            {result.decisions.map(({ text, checkpoint }, index) => (
              <li key={index}>
                <p>{text}</p>
                {checkpointLabel(checkpoint)}
              </li>
            ))}
          </ol>
        ) : (
          <p>None stated.</p>
        )}
      </details>
      <details>
        <summary>Tested · {task.verified_count}</summary>
        {result.verified.length ? (
          <ol>
            {result.verified.map((item) => {
              const outcomes = [...item.outcomes].sort(
                (a, b) => Date.parse(b.at) - Date.parse(a.at),
              );
              const independent = outcomes.find(
                (outcome) => outcome.independent && outcome.pass,
              );
              const failure = outcomes.find(
                (outcome) =>
                  !outcome.pass &&
                  (!independent ||
                    Date.parse(outcome.at) > Date.parse(independent.at)),
              );
              const source =
                item.state === "checked"
                  ? independent?.by.name
                  : item.state === "failed"
                    ? failure?.by.name
                    : item.state === "claimed_pass"
                      ? task.agent.name
                      : undefined;
              return (
                <li key={item.key}>
                  <strong>
                    {item.key} · {item.what}
                  </strong>
                  <p>
                    {verifiedStamp?.(item.state)}
                    {item.state === "not_run" ? (
                      verifiedStamp ? null : (
                        "Not run"
                      )
                    ) : (
                      <> {[source, item.outcome].filter(Boolean).join(" · ")}</>
                    )}
                  </p>
                  {item.evidence && (
                    <Evidence {...context} fact={item.evidence} />
                  )}
                  <p>{checkpointLabel(item.checkpoint)}</p>
                  {!!outcomes.length && (
                    <ul aria-label="Outcomes">
                      {outcomes.map((outcome, index) => (
                        <li key={index}>
                          {outcome.by.name} ·{" "}
                          {outcome.pass ? "Pass" : "Failure"} ·{" "}
                          <time dateTime={outcome.at}>{outcome.at}</time>
                          {" · "}
                          {outcome.independent ? "Independent" : "Reported"}
                          {outcome.note && <> · {outcome.note}</>}
                          {outcome.evidence && (
                            <>
                              {" "}
                              ·{" "}
                              <Evidence {...context} fact={outcome.evidence} />
                            </>
                          )}
                        </li>
                      ))}
                    </ul>
                  )}
                </li>
              );
            })}
          </ol>
        ) : (
          <p>None stated.</p>
        )}
      </details>
      <details>
        <summary>Open notes</summary>
        {result.open.length ? (
          <ol>
            {result.open.map(({ text, checkpoint, passage }, index) => (
              <li key={index}>
                <p>{text}</p>
                {passage && (
                  <blockquote>
                    <Evidence {...context} fact={passage} />
                  </blockquote>
                )}
                {checkpointLabel(checkpoint)}
              </li>
            ))}
          </ol>
        ) : (
          <p>None stated.</p>
        )}
      </details>
      <details>
        <summary>Next step</summary>
        <p>{result.next || "None stated."}</p>
      </details>
      <details>
        <summary>Agent confidence</summary>
        <p>
          {task.agent.name} · {result.confidence.level} ·{" "}
          {result.confidence.reason}
        </p>
      </details>
      <details>
        <summary>Related tasks</summary>
        {task.related_tasks.length ? (
          <ul>
            {task.related_tasks.map((entry) => (
              <li key={entry.id}>
                {entry.key} · {entry.title} · {resultReviewWords[entry.review]}
              </li>
            ))}
          </ul>
        ) : (
          <p>None stated.</p>
        )}
      </details>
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
  ...context
}: ReviewNavigation & {
  proposal: Extract<DecisionReview, { kind: "knowledge" }>["proposals"][number];
  phone: boolean;
  approve?: () => void;
  decline?: ReturnType<KnowledgeReviewActions["decline"]>;
  suspended?: boolean;
}) {
  const [declining, setDeclining] = useState(false);
  const { change, proposed_by: proposer } = proposal;
  const author = proposalAuthor(proposer);
  return (
    <details open className={css.reviewEvidence}>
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
      <h4>Difference</h4>
      {Array.isArray(change.difference) ? (
        <TextLines lines={change.difference} />
      ) : (
        <>
          <LargeText {...change.difference.too_large} />
          {proposal.previousBody !== undefined && (
            <>
              <h4>Version in force when proposed</h4>
              <MarkdownView
                markdown={proposal.previousBody}
                headingLevel={4}
                variant="compact"
              />
            </>
          )}
        </>
      )}
      {!!proposal.effects.length && <TextLines lines={proposal.effects} />}
      {proposal.similar && (
        <>
          <h4>Similar entries</h4>
          <TextLines lines={proposal.similar} />
        </>
      )}
      <h4>Folder after approval</h4>
      <TextLines lines={change.folder} />
      {change.entry ? (
        <section aria-label="Entry after approval">
          <h4>{change.entry.name}</h4>
          <p>
            {change.entry.path} · {change.entry.rule ? "Rule" : "Reference"}
          </p>
          <p>{change.entry.summary}</p>
          {typeof change.entry.body === "string" ? (
            <MarkdownView
              markdown={change.entry.body}
              headingLevel={4}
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
}: {
  before: TermValue;
  after: TermValue;
  redline: boolean;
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
      headingLevel={3}
    />
  );
}

export function GoalProposal({
  review,
  previewPips = false,
  showPreview = true,
  redline = false,
}: {
  review: Extract<DecisionReview, { kind: "goal" | "goal-terms" }>;
  previewPips?: boolean;
  showPreview?: boolean;
  redline?: boolean;
}) {
  if (review.kind === "goal-terms") {
    const { terms, owner } = review;
    return (
      <section aria-label="Proposed goal terms" className={css.reviewEvidence}>
        <h3>Proposed terms · version {terms.version}</h3>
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
    <section aria-label="Proposed goal change" className={css.reviewEvidence}>
      <h3>
        {change.title} · version {change.version}
      </h3>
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
              />
            </dd>
          </div>
        ))}
      </dl>
      {!!change.effects.length && <TextLines lines={change.effects} />}
      {showPreview && (
        <>
          <h4>After approval</h4>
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
      return <ResultReview {...context} review={review} />;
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

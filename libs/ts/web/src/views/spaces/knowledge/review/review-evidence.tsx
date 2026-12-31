"use client";

import { useFormats } from "@lorebay/ui/format";
import { DiffView } from "@lorebay/ui/diff-view";
import { FactMeter, type Fact } from "@lorebay/ui/fact-list";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { TextEnd } from "@lorebay/ui/read-first";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { keepTogether } from "../../space-words";
import {
  entriesIn,
  entryAddress,
  knowledgeFolderOptions,
} from "../library/model";
import {
  folderLabel,
  decisionFor,
  isRuleChange,
  previewApprovals,
  reviewAfter,
  reviewChangeKey,
  summaryRevision,
  type Decisions,
  type ReviewContext,
  type ReviewDrafts,
  type ReviewChange as Change,
  type ReviewProposal as Proposal,
} from "./review-model";
import {
  ChangeToDecide,
  ruleRowLabels,
  type ChangeFacts,
} from "./change-to-decide";
import type { ruleImpact } from "./rule-confirmation";
import css from "./focused-review.module.css";

export type DiffLayout = "inline" | "side-by-side";

const isolate = (value: string) => `\u2068${value}\u2069`;

function ResultPreview({
  proposal,
  decisions,
  drafts,
  selected,
  context,
  links,
}: {
  context: ReviewContext;
  proposal: Proposal;
  decisions: Decisions;
  drafts: ReviewDrafts;
  selected: Change;
  links: Readonly<Record<string, MarkdownEntryLink>>;
}) {
  const t = useTranslations();
  const format = useFormats();
  const approved = previewApprovals(proposal, decisions, drafts, selected.id);
  // The selected change's base already holds what was approved before it.
  const root = context.preview({ ...proposal, changes: [selected] }, approved);
  const entries = entriesIn(root);
  const location = entryAddress(root, selected.entryId);
  const folder =
    (location &&
      (folderLabel(context.folders, location.path) ??
        folderLabel(
          knowledgeFolderOptions(root, format.compare),
          location.path,
        ))) ??
    context.folderName;
  const entry = entries.find((item) => item.id === selected.entryId);
  const removed =
    entry?.removed ||
    (selected.kind === "remove" &&
      !selected.stale &&
      decisionFor(selected, approved)?.kind === "approved");
  return (
    <div className={css.preview}>
      <header className={css.head}>
        <h3>{t("web.knowledgeReview.reviewEvidence.previewAsApproved")}</h3>
        <p className={css.meta}>
          {t.rich("web.knowledgeReview.reviewEvidence.folderLabel", {
            folder,
            value: (name) => <bdi>{name}</bdi>,
          })}
        </p>
      </header>
      <section className={css.previewEntry}>
        <h4>{entry?.name ?? proposal.title}</h4>
        {removed ? (
          <p>
            {t.rich("web.knowledgeReview.reviewEvidence.removedFrom", {
              folder,
              value: (name) => <bdi>{name}</bdi>,
            })}
          </p>
        ) : entry && !entry.proposed ? (
          <>
            {entry.summary && <p className={css.meta}>{entry.summary}</p>}
            <MarkdownView
              markdown={entry.body}
              entries={links}
              headingLevel={4}
              variant="review"
            />
          </>
        ) : (
          <p>
            {t.rich("web.knowledgeReview.reviewEvidence.noNewEntry", {
              folder,
              value: (name) => <bdi>{name}</bdi>,
            })}
          </p>
        )}
      </section>
    </div>
  );
}

export function ChangeEvidence({
  proposal,
  change,
  layout,
  decisions,
  drafts,
  links,
  onViewed,
  textKey,
  context,
  kindLine,
  impact,
  pending = false,
  why,
  tools,
  detailsOpen,
  titleLevel = 3,
  markRule,
}: {
  context: ReviewContext;
  proposal: Proposal;
  change: Change;
  layout: DiffLayout;
  decisions: Decisions;
  drafts: ReviewDrafts;
  links: Readonly<Record<string, MarkdownEntryLink>>;
  onViewed: (id: string, revision: string) => void;
  textKey?: string;
  /** What the change does and where, drawn at the top of the sheet band. */
  kindLine?: ReactNode;
  /** Computed Rules limit impact, shown as a row when present on a pending Rule change. */
  impact?: ReturnType<typeof ruleImpact>;
  pending?: boolean;
  why?: string;
  /** Controls that stand right above the text. */
  tools?: ReactNode;
  detailsOpen?: boolean;
  /** Level of the heading that titles this change; the change's Markdown headings rank below it. */
  titleLevel?: 2 | 3;
  /** Set where no line above names an edit to a Rule. */
  markRule?: boolean;
}) {
  const t = useTranslations();
  const start = useRef<HTMLSpanElement>(null);
  const end = useRef<HTMLDivElement>(null);
  const { id } = change;
  const subject = proposal.changes.find((item) => item.id === id);
  const revision = subject && reviewChangeKey(proposal.id, subject);
  const edits = decisions[id] ?? drafts[id];
  const after = reviewAfter(change, edits, context);

  useLayoutEffect(() => {
    if (
      change.stale ||
      revision === undefined ||
      !start.current ||
      !end.current
    )
      return;
    let active = true;
    const seen = new Set<Element>();
    const observer = new IntersectionObserver(
      (entries) => {
        if (!active) return;
        for (const entry of entries) {
          if (entry.isIntersecting && entry.intersectionRatio === 1) {
            seen.add(entry.target);
          }
        }
        if (seen.size === 2) {
          active = false;
          onViewed(id, revision);
          observer.disconnect();
        }
      },
      { threshold: 1 },
    );
    observer.observe(start.current);
    observer.observe(end.current);
    return () => {
      active = false;
      observer.disconnect();
    };
  }, [change.stale, id, layout, onViewed, revision]);

  if (change.erasure) {
    return (
      <p className={css.outcome}>
        {t("web.knowledgeReview.focusedReview.erasedNote")}
      </p>
    );
  }

  const rule = isRuleChange(change, context);
  const isNew = change.kind === "new";
  const isNewRule = isNew && rule;
  const stopsOrRemoves = change.rule === false || change.kind === "remove";
  const edited =
    edits?.destinationPath &&
    folderLabel(context.folders, edits.destinationPath);
  const folder = edited ?? change.destinationFolder;
  const leaf = change.address?.split("/").at(-1);
  const facts: ChangeFacts = {
    goesIn: isNew ? folder : undefined,
    movesTo:
      change.kind === "move" || change.destinationPath ? folder : undefined,
    address:
      leaf && edits?.destinationPath
        ? [...edits.destinationPath, leaf].join("/")
        : change.address,
    title: change.nameBefore ? (edits?.name ?? change.name) : undefined,
    summary: isNew ? undefined : summaryRevision(change),
    rule:
      (change.rule ?? change.kind === "rule") && !change.ruleBefore
        ? isNewRule && kindLine
          ? undefined
          : "becomes"
        : change.ruleBefore && stopsOrRemoves
          ? "stops"
          : markRule && change.ruleBefore
            ? "changes"
            : undefined,
    effects: change.effects,
    removes: change.kind === "remove",
  };
  const labels = ruleRowLabels(t);
  const showFutureRuleRows =
    rule && pending && !change.stale && !change.withdrawn;
  const rows: Fact[] = showFutureRuleRows
    ? [
        ...(!stopsOrRemoves
          ? [
              {
                id: "who-reads",
                label: labels.whoReads,
                value: labels.everyAgent,
              },
            ]
          : []),
        ...(impact
          ? [
              {
                id: "rules-limit",
                label: labels.rulesLimit,
                value: (
                  <span className={css.ruleLimitValue}>
                    <LtrValue>
                      {labels.limitChange(
                        impact.beforeLabel,
                        impact.afterLabel,
                      )}
                    </LtrValue>
                  </span>
                ),
                figure: <FactMeter share={Math.min(1, impact.share)} />,
              },
            ]
          : []),
      ]
    : [];
  const underRows =
    showFutureRuleRows && impact?.restriction ? (
      <p className={css.outcome} role="status">
        {impact.restriction}
      </p>
    ) : undefined;

  const rendersBodyDiff =
    !isNew && !change.textUnchanged && (rule || change.before !== after);
  return (
    <div className={css.evidence}>
      <span ref={start} className={css.sentinel} aria-hidden="true" />
      <ChangeToDecide
        kindLine={kindLine}
        ruleText={rule}
        summary={isNew ? change.summary : undefined}
        why={why}
        facts={facts}
        sheet={{
          rows,
          underRows,
          hideSummary: rendersBodyDiff ? true : undefined,
        }}
        detailsOpen={detailsOpen}
        end={
          <>
            {/* In flow after the text, so it is seen only once the text's end was. */}
            <div ref={end} className={css.textEnd} aria-hidden="true" />
            {textKey && <TextEnd textKey={textKey} />}
          </>
        }
        details={
          <>
            {(change.key || change.path) && (
              <p className={css.effect}>
                {keepTogether(
                  [change.key, change.path].filter(Boolean).join(" · "),
                )}
              </p>
            )}
            {change.writtenFor && (
              <p className={css.effect} dir="auto">
                {t("web.knowledge.writtenFor", { version: change.writtenFor })}
              </p>
            )}
            {!!change.similar?.length && (
              <p className={css.effect}>
                {t("web.knowledgeReview.reviewEvidence.similarEntries", {
                  entries: change.similar.map(isolate).join(" · "),
                })}
              </p>
            )}
            <p className={css.effect} dir="auto">
              {edited
                ? t("web.knowledge.movesTo", { folder: isolate(edited) })
                : change.placement}
            </p>
            <ResultPreview
              context={context}
              proposal={proposal}
              selected={change}
              decisions={decisions}
              drafts={drafts}
              links={links}
            />
          </>
        }
      >
        {tools}
        {isNew ? (
          <MarkdownView
            markdown={after}
            entries={links}
            headingLevel={titleLevel === 2 ? 3 : 4}
            topDepth="first"
            variant="review"
          />
        ) : (
          rendersBodyDiff && (
            <DiffView
              path=""
              title=""
              changes={[
                {
                  byline: null,
                  summary: summaryRevision(change),
                  body: { before: change.before, after },
                },
              ]}
              entries={links}
              surface="embedded"
              context={rule ? "full" : "folded"}
              header="legend"
              inlineSummary
              headingLevel={titleLevel}
              layout={layout}
            />
          )
        )}
      </ChangeToDecide>
    </div>
  );
}

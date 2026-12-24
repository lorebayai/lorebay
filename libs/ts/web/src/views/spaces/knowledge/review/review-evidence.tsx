"use client";

import { DiffView } from "@lorebay/ui/diff-view";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { useContext, useLayoutEffect, useRef, type ReactNode } from "react";
import { useTranslations } from "#translator";
import { FrameWebBase } from "../../../../shell/app-frame";
import { keepTogether } from "../../space-words";
import {
  entriesIn,
  entryAddress,
  knowledgeFolderOptions,
  knowledgeLinks,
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
import { ChangeToDecide, type ChangeFacts } from "./change-to-decide";
import css from "./focused-review.module.css";

export type DiffLayout = "inline" | "side-by-side";

export function ResultPreview({
  proposal,
  decisions,
  drafts,
  selected,
  context,
}: {
  context: ReviewContext;
  proposal: Proposal;
  decisions: Decisions;
  drafts: ReviewDrafts;
  selected: Change;
}) {
  const inheritedBase = useContext(FrameWebBase);
  const changes = proposal.changes.filter(({ id }) => id === selected.id);
  const approved = previewApprovals(proposal, decisions, drafts, selected.id);
  const root = context.preview(proposal, approved);
  const entries = entriesIn(root);
  const { markdown } = knowledgeLinks(root, context.baseHref, entries, {
    base: context.webBase ?? inheritedBase,
    navigation: context.navigation,
  });
  const previewFolders = knowledgeFolderOptions(root);
  const ids = [...new Set(changes.map(({ entryId }) => entryId))];
  const subjects = ids.map((id) => {
    const entry = entries.find((item) => item.id === id);
    const location = entryAddress(root, id);
    const folder =
      location &&
      (folderLabel(context.folders, location.path) ??
        folderLabel(previewFolders, location.path));
    const removed =
      entry?.removed ||
      changes.some(
        (change) =>
          change.entryId === id &&
          change.kind === "remove" &&
          !change.stale &&
          decisionFor(change, approved)?.kind === "approved",
      );
    return { id, entry, folder: folder ?? context.folderName, removed };
  });
  const firstFolder = subjects[0]?.folder;
  const folder = subjects.every((subject) => subject.folder === firstFolder)
    ? (firstFolder ?? context.folderName)
    : context.folderName;
  return (
    <div className={css.preview}>
      <header className={css.head}>
        <h3>Preview as approved</h3>
        <p className={css.meta}>Folder · {folder}</p>
      </header>
      {subjects.map(({ id, entry, folder: place, removed }) => (
        <section key={id} className={css.previewEntry}>
          <h4>{entry?.name ?? proposal.title}</h4>
          {place !== folder && <p className={css.meta}>Location · {place}</p>}
          {removed ? (
            <p>Removed from {place}.</p>
          ) : entry && !entry.proposed ? (
            <>
              {entry.summary && <p className={css.meta}>{entry.summary}</p>}
              <MarkdownView
                markdown={entry.body}
                entries={markdown}
                headingLevel={4}
                variant="compact"
              />
            </>
          ) : (
            <p>No new entry in {place}.</p>
          )}
        </section>
      ))}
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
  context,
  why,
  tools,
  detailsOpen,
  titleLevel = 3,
}: {
  context: ReviewContext;
  proposal: Proposal;
  change: Change;
  layout: DiffLayout;
  decisions: Decisions;
  drafts: ReviewDrafts;
  links: Readonly<Record<string, MarkdownEntryLink>>;
  onViewed: (id: string, revision: string) => void;
  why?: string;
  /** Controls that stand right above the text. */
  tools?: ReactNode;
  detailsOpen?: boolean;
  /** Level of the heading that titles this change; the change's Markdown headings rank below it. */
  titleLevel?: 2 | 3;
}) {
  const t = useTranslations();
  const start = useRef<HTMLSpanElement>(null);
  const end = useRef<HTMLSpanElement>(null);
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

  const rule = isRuleChange(change, context);
  const isNew = change.kind === "new";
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
        ? "becomes"
        : change.ruleBefore &&
            (change.rule === false || change.kind === "remove")
          ? "stops"
          : undefined,
    effects: change.effects,
    removes: change.kind === "remove",
  };

  return (
    <div className={css.evidence}>
      <span ref={start} className={css.sentinel} aria-hidden="true" />
      <ChangeToDecide
        summary={isNew ? change.summary : undefined}
        why={why}
        facts={facts}
        detailsOpen={detailsOpen}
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
              <p className={css.effect}>
                {t("web.knowledge.writtenFor", { version: change.writtenFor })}
              </p>
            )}
            {!!change.similar?.length && (
              <p className={css.effect}>
                Similar entries · {change.similar.join(" · ")}
              </p>
            )}
            <p className={css.effect}>
              {edited ? `Moves to ${edited}.` : change.placement}
            </p>
            <ResultPreview
              context={context}
              proposal={proposal}
              selected={change}
              decisions={decisions}
              drafts={drafts}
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
            variant="compact"
          />
        ) : (
          !change.textUnchanged &&
          (rule || change.before !== after) && (
            <DiffView
              path=""
              title=""
              changes={[
                { byline: null, body: { before: change.before, after } },
              ]}
              entries={links}
              surface="embedded"
              context={rule ? "full" : "folded"}
              header="legend"
              headingLevel={titleLevel}
              layout={layout}
            />
          )
        )}
        <span ref={end} className={css.sentinel} aria-hidden="true" />
      </ChangeToDecide>
    </div>
  );
}

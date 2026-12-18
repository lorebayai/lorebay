"use client";

import { DiffView } from "@lorebay/ui/diff-view";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { useContext, useLayoutEffect, useRef } from "react";
import { FrameWebBase } from "../../../../shell/app-frame";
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
  selected?: Change;
}) {
  const inheritedBase = useContext(FrameWebBase);
  const changes = selected
    ? proposal.changes.filter(({ id }) => id === selected.id)
    : proposal.changes;
  const approved = previewApprovals(proposal, decisions, drafts, selected?.id);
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
        <h3>{selected ? "Result" : "Preview as approved"}</h3>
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
  result,
  decisions,
  drafts,
  links,
  onViewed,
  context,
  titleLevel = 3,
}: {
  context: ReviewContext;
  proposal: Proposal;
  change: Change;
  layout: DiffLayout;
  result: boolean;
  decisions: Decisions;
  drafts: ReviewDrafts;
  links: Readonly<Record<string, MarkdownEntryLink>>;
  onViewed: (id: string, revision: string) => void;
  /** Level of the heading that titles this change; the change's Markdown headings rank below it. */
  titleLevel?: 2 | 3;
}) {
  const start = useRef<HTMLSpanElement>(null);
  const end = useRef<HTMLSpanElement>(null);
  const { id } = change;
  const subject = proposal.changes.find((item) => item.id === id);
  const revision = subject && reviewChangeKey(proposal.id, subject);
  const edits = decisions[id] ?? drafts[id];
  const after = reviewAfter(change, edits, context);

  useLayoutEffect(() => {
    if (
      result ||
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
  }, [change.stale, id, layout, onViewed, result, revision]);

  const full =
    isRuleChange(change, context) ||
    Math.max(change.before.split(/\s+/u).length, after.split(/\s+/u).length) >
      200;

  const summary = summaryRevision(change);
  const omitBody =
    summary !== undefined &&
    change.before === after &&
    !isRuleChange(change, context);

  if (result) {
    return (
      <ResultPreview
        context={context}
        proposal={proposal}
        selected={change}
        decisions={decisions}
        drafts={drafts}
      />
    );
  }

  return (
    <div className={css.evidence}>
      <span ref={start} className={css.sentinel} aria-hidden="true" />
      <DiffView
        className={css.changeDiff}
        path=""
        title=""
        changes={[
          {
            byline: null,
            ...(omitBody ? {} : { body: { before: change.before, after } }),
            ...(summary ? { summary } : {}),
          },
        ]}
        entries={links}
        surface="embedded"
        context={full ? "full" : "folded"}
        header="legend"
        headingLevel={titleLevel}
        layout={layout}
      />
      {["move", "new"].includes(change.kind) && (
        <p className={css.effect}>
          {change.kind === "move" && edits?.destinationPath
            ? `Moves to ${folderLabel(context.folders, edits.destinationPath) ?? context.folderName}.`
            : change.placement}
        </p>
      )}
      {change.similar?.length && change.kind === "new" ? (
        <p className={css.effect}>
          Similar entries · {change.similar.join(" · ")}
        </p>
      ) : null}
      {change.effects.length > 0 && (
        <p className={css.effect}>{change.effects.join(" ")}</p>
      )}
      <span ref={end} className={css.sentinel} aria-hidden="true" />
    </div>
  );
}

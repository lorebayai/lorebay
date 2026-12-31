"use client";

import { DiffView } from "@lorebay/ui/diff-view";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { useFormats } from "@lorebay/ui/format";
import { LtrValue } from "@lorebay/ui/ltr-value";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "@lorebay/ui/markdown-view";
import { TextEnd } from "@lorebay/ui/read-first";
import {
  ArrowRight,
  FileText,
  History,
  Paperclip,
  TriangleAlert,
} from "lucide-react";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { useTranslations } from "#translator";
import {
  entriesIn,
  entryAddress,
  folderHue,
  knowledgeBacklinks,
  knowledgeFolderOptions,
} from "../library/model";
import { SheetDetails } from "../../../../shell/sheet-details";
import {
  decisionFor,
  folderLabel,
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
import { FileChange } from "./changed-files";
import type { ruleImpact } from "./rule-confirmation";
import { coverColors } from "@lorebay/ui/cover";
import css from "./focused-review.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;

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

interface EvidenceProps {
  context: ReviewContext;
  proposal: Proposal;
  change: Change;
  decisions: Decisions;
  drafts: ReviewDrafts;
  links: Readonly<Record<string, MarkdownEntryLink>>;
}

function ChangeText({
  context,
  change,
  decisions,
  drafts,
  links,
}: Omit<EvidenceProps, "proposal">) {
  const after =
    change.kind === "remove"
      ? ""
      : reviewAfter(change, decisions[change.id] ?? drafts[change.id], context);
  const rule = isRuleChange(change, context);
  const summary = summaryRevision(change);
  if (change.kind === "new") {
    return (
      <>
        {change.summary && (
          <p className={css.bandSummary} dir="auto">
            {change.summary}
          </p>
        )}
        <MarkdownView
          markdown={after}
          entries={links}
          headingLevel={3}
          topDepth="first"
          variant="review"
        />
      </>
    );
  }
  const unchanged = change.textUnchanged || change.before === after;
  if (unchanged && !summary) {
    return rule ? (
      <MarkdownView
        markdown={change.before}
        entries={links}
        headingLevel={3}
        variant="review"
      />
    ) : null;
  }
  const whole = rule || changedWords(change.before, after) > wholeTextWords;
  return (
    <DiffView
      path=""
      title=""
      changes={[
        {
          byline: null,
          body: {
            before: change.before,
            after: unchanged ? change.before : after,
          },
          ...(summary && { summary }),
        },
      ]}
      entries={links}
      surface="embedded"
      context={whole ? "full" : "changedOnly"}
      header="legend"
      headingLevel={2}
      layout="inline"
      inlineSummary
    />
  );
}

/** The changed text, which reports itself seen once its start and end were both in view. */
export function ChangeEvidence({
  proposal,
  onViewed,
  textKey,
  ...rest
}: EvidenceProps & {
  onViewed: (id: string, revision: string) => void;
  textKey?: string;
}) {
  const t = useTranslations();
  const { change, context } = rest;
  const start = useRef<HTMLSpanElement>(null);
  const end = useRef<HTMLSpanElement>(null);
  const { id } = change;
  const subject = proposal.changes.find((item) => item.id === id);
  const revision = subject && reviewChangeKey(proposal.id, subject);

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
  }, [change.stale, id, onViewed, revision]);

  if (change.erasure) {
    return (
      <p className={css.outcome}>
        {t("web.knowledgeReview.focusedReview.erasedNote")}
      </p>
    );
  }

  const text = <ChangeText {...rest} />;
  const rule = isRuleChange(change, context);
  const unchanged =
    change.kind !== "new" &&
    change.kind !== "remove" &&
    !rule &&
    !summaryRevision(change) &&
    (change.textUnchanged || change.before === change.after);

  return (
    <div className={css.evidence}>
      <span ref={start} className={css.sentinel} aria-hidden="true" />
      <div>
        {!unchanged && <div className={css.band}>{text}</div>}
        {/* In flow after the text, so it is seen only once the text's end was. */}
        <span ref={end} className={css.textEnd} aria-hidden="true" />
        {textKey && <TextEnd textKey={textKey} />}
      </div>
    </div>
  );
}

function Effect({
  icon,
  tone,
  children,
}: {
  icon: ReactNode;
  tone?: "warning";
  children: ReactNode;
}) {
  return (
    <li className={css.effect} data-tone={tone}>
      {icon}
      <span>{children}</span>
    </li>
  );
}

/** What approving does, one line each; a phone keeps only what it breaks. */
export function ChangeEffects({
  context,
  proposal,
  change,
  decisions,
  drafts,
  impact,
  pending,
  part,
}: Omit<EvidenceProps, "links"> & {
  impact?: ReturnType<typeof ruleImpact>;
  pending: boolean;
  /** A phone splits them: "sight" is what breaks, moves or renames. */
  part?: "sight" | "behind";
}) {
  const t = useTranslations();
  const format = useFormats();
  if (change.erasure || change.stale) return null;
  const edits = decisions[change.id] ?? drafts[change.id];
  const rule = isRuleChange(change, context);
  const stopsRule = change.rule === false || change.kind === "remove";
  const arrow = <ArrowRight aria-hidden="true" />;
  const warning = <TriangleAlert aria-hidden="true" />;
  const bdi = (value: ReactNode) => <bdi>{value}</bdi>;

  const entry = context.entries.find(({ id }) => id === change.entryId);
  const linking =
    change.kind === "remove" && entry
      ? knowledgeBacklinks(entry, context.entries, format.compare).length
      : 0;
  const named = (change.breaks ?? []).map(({ entry: name, links }) => (
    <Effect key={`breaks-${name}`} icon={warning} tone="warning">
      {t.rich("web.knowledgeReview.change.breaks", {
        links,
        name,
        entry: bdi,
      })}
    </Effect>
  ));
  const breaks = [
    linking > 0 && (
      <Effect key="linked" icon={warning} tone="warning">
        {t("web.knowledgeReview.change.linksBreak", { count: linking })}
      </Effect>
    ),
    pending && impact?.restriction && (
      <Effect key="restriction" icon={warning} tone="warning">
        {impact.restriction}
      </Effect>
    ),
  ].filter(Boolean);

  const edited =
    edits?.destinationPath &&
    folderLabel(context.folders, edits.destinationPath);
  const moved =
    change.kind === "move" || change.destinationPath || edited
      ? (edited ?? change.destinationFolder)
      : undefined;
  const root = moved
    ? context.preview({ ...proposal, changes: [change] }, {})
    : undefined;
  const location = root ? entryAddress(root, change.entryId) : undefined;
  const from =
    root &&
    location &&
    (folderLabel(context.folders, location.path) ??
      folderLabel(knowledgeFolderOptions(root, format.compare), location.path));
  const renamed = change.nameBefore ? (edits?.name ?? change.name) : undefined;
  const leaf = change.address?.split("/").at(-1);
  const address =
    leaf && edits?.destinationPath
      ? [...edits.destinationPath, leaf].join("/")
      : change.address;
  const folderHueOf =
    change.kind === "new" && change.destinationFolder
      ? folderHue(
          (edits?.destinationPath ?? change.destinationPath)?.[0] ??
            change.folderPath?.[0] ??
            change.destinationFolder,
        )
      : undefined;

  const files = (
    [
      ["attaches", change.attached ?? []],
      ["removes", change.removed ?? []],
    ] as const
  ).flatMap(([kind, list]) =>
    list.map((file) => (
      <li key={file.id} className={css.effect} dir="auto">
        <Paperclip aria-hidden="true" />
        <FileChange navigation={context.navigation} change={kind} file={file} />
      </li>
    )),
  );

  const rest = [
    part !== "sight" && pending && rule && !change.withdrawn && (
      <Effect key="rule" icon={arrow}>
        {stopsRule
          ? t("web.knowledgeReview.change.ruleStops")
          : impact
            ? t.rich("web.knowledgeReview.change.ruleSpace", {
                share: impact.afterLabel,
                value: (chunks) => <LtrValue>{chunks}</LtrValue>,
              })
            : t("web.knowledgeReview.change.rule")}
      </Effect>
    ),
    part !== "behind" && change.kind !== "new" && moved && (
      <Effect key="moves" icon={arrow}>
        {t.rich("web.knowledgeReview.change.moves", {
          known: from && from !== moved ? "yes" : "no",
          from: from ?? "",
          to: moved,
          source: bdi,
          target: bdi,
        })}
      </Effect>
    ),
    part !== "behind" && renamed && (
      <Effect key="renames" icon={arrow}>
        {t.rich("web.knowledgeReview.change.renames", {
          from: change.nameBefore ?? "",
          to: renamed,
          source: bdi,
          target: bdi,
        })}
      </Effect>
    ),
    part !== "behind" && address && (
      <Effect key="address" icon={arrow}>
        {t.rich("web.knowledgeReview.change.address", {
          path: address,
          value: (chunks) => <LtrValue>{chunks}</LtrValue>,
        })}
      </Effect>
    ),
    ...(part === "sight" ? [] : change.effects).map((effect) => (
      <Effect key={effect} icon={arrow}>
        <span dir="auto">{effect}</span>
      </Effect>
    )),
    part !== "sight" && !!change.similar?.length && (
      <Effect key="similar" icon={<FileText aria-hidden="true" />}>
        {t("web.knowledgeReview.reviewEvidence.similarEntries", {
          entries: change.similar.map(isolate).join(" · "),
        })}
      </Effect>
    ),
    part !== "sight" && change.kind === "remove" && (
      <Effect key="restore" icon={<History aria-hidden="true" />}>
        {t("web.knowledgeReview.change.restore")}
      </Effect>
    ),
    part !== "sight" && folderHueOf && (
      <Effect
        key="goes-in"
        icon={
          <i
            className={[css.swatch, coverColors(folderHueOf)].join(" ")}
            aria-hidden="true"
          />
        }
      >
        {t.rich("web.knowledgeReview.change.goesIn", {
          folder: edited ?? change.destinationFolder ?? "",
          value: bdi,
        })}
      </Effect>
    ),
  ].filter(Boolean);
  const warned = part === "behind" ? [] : [...breaks, ...named];

  const shownFiles = part === "behind" ? [] : files;

  return warned.length + shownFiles.length + rest.length ? (
    <ul className={css.effects}>
      {shownFiles}
      {part !== "behind" && breaks}
      {rest}
      {part !== "behind" && named}
    </ul>
  ) : null;
}

/** The entry as approving would leave it. */
function ResultPreview({
  context,
  proposal,
  change,
  decisions,
  drafts,
  links,
}: EvidenceProps) {
  const t = useTranslations();
  const format = useFormats();
  const approved = previewApprovals(proposal, decisions, drafts, change.id);
  // The selected change's base already holds what was approved before it.
  const root = context.preview({ ...proposal, changes: [change] }, approved);
  const location = entryAddress(root, change.entryId);
  const folder =
    (location &&
      (folderLabel(context.folders, location.path) ??
        folderLabel(
          knowledgeFolderOptions(root, format.compare),
          location.path,
        ))) ??
    context.folderName;
  const entry = entriesIn(root).find((item) => item.id === change.entryId);
  const removed =
    entry?.removed ||
    (change.kind === "remove" &&
      !change.stale &&
      decisionFor(change, approved)?.kind === "approved");
  const value = (name: ReactNode) => <bdi>{name}</bdi>;
  const name = entry?.name ?? proposal.title;
  const renamed = name !== change.title;
  return (
    <section className={css.preview}>
      {renamed && <h3 dir="auto">{name}</h3>}
      <p className={css.meta}>
        {t.rich("web.knowledgeReview.reviewEvidence.folderLabel", {
          folder,
          value,
        })}
      </p>
      {removed ? (
        <p>
          {t.rich("web.knowledgeReview.reviewEvidence.removedFrom", {
            folder,
            value,
          })}
        </p>
      ) : entry && !entry.proposed ? (
        <>
          {entry.summary && <p className={css.meta}>{entry.summary}</p>}
          <MarkdownView
            markdown={entry.body}
            entries={links}
            headingLevel={renamed ? 4 : 3}
            topDepth="first"
            variant="review"
          />
        </>
      ) : (
        <p>
          {t.rich("web.knowledgeReview.reviewEvidence.noNewEntry", {
            folder,
            value,
          })}
        </p>
      )}
    </section>
  );
}

/** A phone opens its own sheet, so the pinned foot never cuts a second scroll area. */
function Behind({
  label,
  phone,
  defaultOpen,
  children,
}: {
  label: ReactNode;
  phone: boolean;
  defaultOpen?: boolean;
  children: ReactNode;
}) {
  const t = useTranslations();
  if (phone) {
    return (
      <SheetDetails phone label={label} backLabel={t("web.knowledge.back")}>
        {children}
      </SheetDetails>
    );
  }
  return (
    <Disclosure className={css.wholeEntry} defaultOpen={defaultOpen}>
      <DisclosureTrigger variant="detail">{label}</DisclosureTrigger>
      <DisclosurePanel className={css.wholeEntryPanel}>
        {children}
      </DisclosurePanel>
    </Disclosure>
  );
}

export function WholeEntry({
  label,
  phone,
  defaultOpen,
  why,
  effects,
  ...rest
}: EvidenceProps & {
  label: string;
  phone: boolean;
  defaultOpen?: boolean;
  why?: ReactNode;
  effects?: ReactNode;
}) {
  const t = useTranslations();
  const { change } = rest;
  const entry = change.kind !== "new" && change.kind !== "remove";
  if (!entry && !why) return null;
  return (
    <Behind label={label} phone={phone} defaultOpen={defaultOpen}>
      {why}
      {effects}
      {change.writtenFor && (
        <p className={css.meta} dir="auto">
          {t("web.knowledge.writtenFor", { version: change.writtenFor })}
        </p>
      )}
      {entry && <ResultPreview {...rest} />}
    </Behind>
  );
}

/** Takes the text's place once the entry has moved on: nothing here can be approved. */
export function StaleNotice({
  change,
  person,
  agent,
}: {
  change: Change;
  person: boolean;
  agent: string;
}) {
  const t = useTranslations();
  return (
    <div className={css.stale}>
      <h3>
        {t("web.knowledgeReview.change.staleTitle", {
          removed: change.staleReason === "removed" ? "yes" : "no",
        })}
      </h3>
      <p>
        {t.rich("web.knowledgeReview.change.staleLine", {
          mine: person ? "person" : "other",
          name: agent,
          value: (name) => <bdi>{name}</bdi>,
        })}
      </p>
    </div>
  );
}

export function StaleWritten({
  person,
  agent,
  phone,
  why,
  ...rest
}: EvidenceProps & {
  person: boolean;
  agent: string;
  phone: boolean;
  why?: ReactNode;
}) {
  const t = useTranslations();
  const { change } = rest;
  return (
    <Behind
      phone={phone}
      label={t.rich("web.knowledgeReview.change.whatWritten", {
        mine: person ? "person" : "other",
        name: agent,
        value: (name) => <bdi>{name}</bdi>,
      })}
    >
      {why}
      {change.writtenFor && (
        <p className={css.meta} dir="auto">
          {t("web.knowledge.writtenFor", { version: change.writtenFor })}
        </p>
      )}
      <div className={css.band}>
        <ChangeText {...rest} />
      </div>
    </Behind>
  );
}

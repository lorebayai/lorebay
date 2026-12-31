"use client";

import { BookOpen, ChevronLeft, ChevronRight } from "lucide-react";
import {
  Fragment,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useTranslations } from "#translator";
import type { Translate } from "../../../messages";
import { useFormats, type Formats } from "../../format";
import { Icon } from "../../icon";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import type { MarkdownEntryLink } from "../markdown-view";
import { diffMarkdown, type DiffRow } from "./diff";
import { DiffCells } from "./diff-context";
import { ComparedDiff, DiffMark, InlineDiff, StackedDiff } from "./diff-body";
import styles from "./diff-view.module.css";

type Revision = { before: string; after: string };
type FieldRevision = Revision & { label: string; ltr?: boolean };

export interface DiffChange {
  /** One adjacent revision pair. Supply the labels exactly as displayed. */
  version?: Revision;
  byline: ReactNode;
  body?: Revision;
  summary?: Revision;
  /** Other changed values, each drawn as a labeled row above the summary. */
  fields?: readonly FieldRevision[];
}

export interface DiffViewProps {
  path: string;
  title: string;
  /** Changes in chronological order. The latest comparison opens first. */
  changes: readonly [DiffChange, ...DiffChange[]];
  labels?: ReactNode;
  notice?: ReactNode;
  entries?: Readonly<Record<string, MarkdownEntryLink>>;
  layout?: "inline" | "side-by-side" | "stacked";
  context?: "folded" | "full" | "changedOnly";
  surface?: "card" | "embedded";
  headingLevel?: 1 | 2 | 3;
  /** `legend` leaves the path, title and byline to the text around the diff. */
  header?: "full" | "legend";
  /** Draws changed summary inline as the first line in the band instead of in the fields table. */
  inlineSummary?: boolean;
  className?: string;
}

function changeCount(
  rows: readonly DiffRow[],
  t: Translate,
  number: Formats["number"],
) {
  const counts = { changed: 0, added: 0, removed: 0 };
  for (const row of rows) {
    if (row.kind !== "unchanged") counts[row.kind]++;
  }
  const messages = {
    changed: "ui.diffView.diffView.changed",
    added: "ui.diffView.diffView.added",
    removed: "ui.diffView.diffView.removed",
  } as const;
  return (Object.keys(counts) as (keyof typeof counts)[])
    .filter((kind) => counts[kind] > 0)
    .map((kind) =>
      t(messages[kind], {
        count: counts[kind],
        formatted: number(counts[kind], { useGrouping: false }),
      }),
    )
    .join(" · ");
}

function FieldValue({ before, after, ltr }: FieldRevision) {
  const t = useTranslations();
  const samePrefix =
    before.length > 0 &&
    after.startsWith(before) &&
    /^\s/u.test(after.slice(before.length));
  const addition = samePrefix ? after.slice(before.length) : after;
  const value = (text: string) => <bdi dir={ltr ? "ltr" : "auto"}>{text}</bdi>;
  if (!before) return <DiffMark kind="addition">{value(after)}</DiffMark>;
  if (!after) return <DiffMark kind="removal">{value(before)}</DiffMark>;
  return t.rich("ui.diffView.diffView.becomes", {
    before: () => value(before),
    arrow: (chunks) => (
      <span className={styles.arrow} aria-hidden="true">
        {chunks}
      </span>
    ),
    sr: (chunks) => <VisuallyHidden>{chunks}</VisuallyHidden>,
    after: () => (
      <bdi dir={ltr ? "ltr" : "auto"}>
        {samePrefix && `${before} `}
        <DiffMark kind="addition">{addition.trimStart()}</DiffMark>
      </bdi>
    ),
  });
}

function Fields({
  fields,
  showBodyState,
}: {
  fields: readonly FieldRevision[];
  showBodyState: boolean;
}) {
  const t = useTranslations();
  return (
    <dl className={styles.fields}>
      {fields.map((field) => (
        <Fragment key={field.label}>
          <dt>{field.label}</dt>
          <dd>
            <FieldValue {...field} />
          </dd>
        </Fragment>
      ))}
      {showBodyState && (
        <>
          <dt>{t("ui.diffView.diffView.body")}</dt>
          <dd className={styles.unchanged}>
            {t("ui.diffView.diffView.unchanged")}
          </dd>
        </>
      )}
    </dl>
  );
}

const headings = ["h1", "h2", "h3"] as const;

export function DiffView({
  path,
  title,
  changes,
  labels,
  notice,
  entries,
  layout = "inline",
  context = "folded",
  surface = "card",
  headingLevel = 1,
  header = "full",
  inlineSummary = false,
  className,
}: DiffViewProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const diffCells = useContext(DiffCells);
  const [distanceFromLatest, setDistance] = useState(0);
  const [announcement, setAnnouncement] = useState("");
  const earlier = useRef<HTMLButtonElement>(null);
  const later = useRef<HTMLButtonElement>(null);
  const pendingFocus = useRef<"earlier" | "later" | undefined>(undefined);
  const index = Math.max(0, changes.length - 1 - distanceFromLatest);
  const change = changes[index] ?? changes[0];
  const { body, summary, version } = change;
  const before = body?.before;
  const after = body?.after;
  const rows = useMemo(
    () =>
      before !== undefined && after !== undefined
        ? diffMarkdown(before, after, diffCells)
        : [],
    [before, after, diffCells],
  );
  const canStepEarlier = index > 0;
  const canStepLater = index + 1 < changes.length;
  const showInlineSummary = Boolean(
    inlineSummary && summary && summary.before !== summary.after,
  );
  const fields = [
    ...(change.fields ?? []),
    ...(summary && !showInlineSummary
      ? [{ label: t("ui.diffView.diffView.summary"), ...summary }]
      : []),
  ].filter((field) => field.before !== field.after);
  const count =
    [
      ...fields.map(({ label }) =>
        t("ui.diffView.diffView.fieldChanged", { label }),
      ),
      changeCount(rows, t, number),
    ]
      .filter(Boolean)
      .join(" · ") || t("ui.diffView.diffView.noChanges");
  const Heading = headings[headingLevel - 1] ?? "h1";

  useLayoutEffect(() => {
    if (pendingFocus.current === "earlier") earlier.current?.focus();
    if (pendingFocus.current === "later") later.current?.focus();
    pendingFocus.current = undefined;
  }, [index]);

  function step(offset: -1 | 1) {
    const next = index + offset;
    const target = changes[next];
    if (!target) return;
    if (next === 0 && offset === -1) pendingFocus.current = "later";
    if (next === changes.length - 1 && offset === 1)
      pendingFocus.current = "earlier";
    setAnnouncement(
      target.version
        ? t("ui.diffView.diffView.versionStep", {
            before: target.version.before,
            after: target.version.after,
          })
        : t("ui.diffView.diffView.changeStep", {
            position: number(next + 1, { useGrouping: false }),
            total: number(changes.length, { useGrouping: false }),
          }),
    );
    setDistance(changes.length - 1 - next);
  }

  const redlineHeadingLevel =
    headingLevel === 1 ? 2 : headingLevel === 2 ? 3 : 4;
  const content = (
    <div className={styles.content}>
      {layout !== "stacked" && (header === "full" || notice) && (
        <header className={styles.header}>
          {header === "full" && (
            <>
              <div className={styles.top} data-variant={header}>
                <p className={styles.path}>{path}</p>
              </div>
              <div className={styles.title}>
                <Heading>{title}</Heading>
                {labels}
              </div>
              <div className={styles.byline}>
                {change.byline}
                {changes.length > 1 && (
                  <div
                    className={styles.stepper}
                    role="group"
                    aria-label={t("ui.diffView.diffView.versions")}
                  >
                    <IconButton
                      ref={earlier}
                      className={styles.step}
                      size="sm"
                      icon={ChevronLeft}
                      label={t("ui.diffView.diffView.earlierChange")}
                      disabled={!canStepEarlier}
                      onClick={() => {
                        step(-1);
                      }}
                    />
                    <span>
                      {version
                        ? `${version.before} → ${version.after}`
                        : `${number(index + 1, { useGrouping: false })} / ${number(changes.length, { useGrouping: false })}`}
                    </span>
                    <IconButton
                      ref={later}
                      className={styles.step}
                      size="sm"
                      icon={ChevronRight}
                      label={t("ui.diffView.diffView.laterChange")}
                      disabled={!canStepLater}
                      onClick={() => {
                        step(1);
                      }}
                    />
                  </div>
                )}
                <span className={styles.count}>
                  <bdi>{count}</bdi>
                </span>
              </div>
            </>
          )}
          {notice && (
            <p className={styles.note}>
              <Icon icon={BookOpen} className={styles.noteIcon} />
              <span>{notice}</span>
            </p>
          )}
        </header>
      )}
      {showInlineSummary && summary && (
        <p className={styles.inlineSummary} dir="auto">
          <FieldValue
            label={t("ui.diffView.diffView.summary")}
            before={summary.before}
            after={summary.after}
          />
        </p>
      )}
      {fields.length > 0 && (
        <Fields
          fields={fields}
          showBodyState={
            body !== undefined && rows.every((row) => row.kind === "unchanged")
          }
        />
      )}
      {body && (
        <div
          key={index}
          className={styles.body}
          data-variant={layout}
          data-context={context}
          data-prose=""
        >
          {layout === "stacked" ? (
            <StackedDiff
              rows={rows}
              entries={entries}
              headingLevel={redlineHeadingLevel}
            />
          ) : (
            <>
              {layout === "side-by-side" && (
                <ComparedDiff
                  rows={rows}
                  entries={entries}
                  headingLevel={redlineHeadingLevel}
                />
              )}
              <div className={styles.inlineLayout}>
                <InlineDiff
                  rows={rows}
                  entries={entries}
                  context={context}
                  onReveal={setAnnouncement}
                  headingLevel={redlineHeadingLevel}
                />
              </div>
            </>
          )}
        </div>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );

  const container = cx(styles.view, className);
  return surface === "card" ? (
    <Card className={container}>{content}</Card>
  ) : (
    <div className={container} data-variant="embedded">
      {content}
    </div>
  );
}

export { ImageCompare, type ImageCompareProps } from "./image-compare";

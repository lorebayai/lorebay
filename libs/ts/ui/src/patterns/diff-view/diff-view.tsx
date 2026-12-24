"use client";

import { BookOpen, ChevronLeft, ChevronRight } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import type { MarkdownEntryLink } from "../markdown-view";
import { diffMarkdown, type DiffRow } from "./diff";
import { ComparedDiff, DiffMark, InlineDiff } from "./diff-body";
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
  layout?: "inline" | "side-by-side";
  context?: "folded" | "full";
  surface?: "card" | "embedded";
  headingLevel?: 1 | 2 | 3;
  /** `legend` leaves the path, title and byline to the text around the diff. */
  header?: "full" | "legend";
  className?: string;
}

function changeCount(rows: readonly DiffRow[]) {
  const counts = { changed: 0, added: 0, removed: 0 };
  for (const row of rows) {
    if (row.kind !== "unchanged") counts[row.kind]++;
  }
  return (Object.keys(counts) as (keyof typeof counts)[])
    .filter((kind) => counts[kind] > 0)
    .map((kind) => `${String(counts[kind])} ${kind}`)
    .join(" · ");
}

function FieldValue({ before, after, ltr }: FieldRevision) {
  const samePrefix =
    before.length > 0 &&
    after.startsWith(before) &&
    /^\s/u.test(after.slice(before.length));
  const addition = samePrefix ? after.slice(before.length) : after;
  const value = (text: string) => <bdi dir={ltr ? "ltr" : "auto"}>{text}</bdi>;
  if (!before) return <DiffMark kind="addition">{value(after)}</DiffMark>;
  if (!after) return <DiffMark kind="removal">{value(before)}</DiffMark>;
  return (
    <>
      {value(before)}{" "}
      <span className={styles.arrow} aria-hidden="true">
        →
      </span>
      <VisuallyHidden> becomes </VisuallyHidden>{" "}
      <bdi dir={ltr ? "ltr" : "auto"}>
        {samePrefix && `${before} `}
        <DiffMark kind="addition">{addition.trimStart()}</DiffMark>
      </bdi>
    </>
  );
}

function Fields({
  fields,
  showBodyState,
}: {
  fields: readonly FieldRevision[];
  showBodyState: boolean;
}) {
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
          <dt>Body</dt>
          <dd className={styles.unchanged}>Unchanged</dd>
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
  className,
}: DiffViewProps) {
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
        ? diffMarkdown(before, after)
        : [],
    [before, after],
  );
  const canStepEarlier = index > 0;
  const canStepLater = index + 1 < changes.length;
  const fields = [
    ...(change.fields ?? []),
    ...(summary ? [{ label: "Summary", ...summary }] : []),
  ].filter((field) => field.before !== field.after);
  const count =
    [...fields.map(({ label }) => `${label} changed`), changeCount(rows)]
      .filter(Boolean)
      .join(" · ") || "No changes";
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
        ? `${target.version.before} to ${target.version.after}`
        : `Change ${String(next + 1)} of ${String(changes.length)}`,
    );
    setDistance(changes.length - 1 - next);
  }

  const redlineHeadingLevel =
    headingLevel === 1 ? 2 : headingLevel === 2 ? 3 : 4;
  const content = (
    <div className={styles.content}>
      <header className={styles.header}>
        <div className={styles.top} data-variant={header}>
          {header === "full" && <p className={styles.path}>{path}</p>}
          <span className={styles.legend} aria-hidden="true">
            <span className={styles.addition}>Added</span>
            <span className={styles.removal}>Removed</span>
          </span>
        </div>
        {header === "full" && (
          <>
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
                  aria-label="Versions"
                >
                  <IconButton
                    ref={earlier}
                    className={styles.step}
                    size="sm"
                    icon={ChevronLeft}
                    label="Earlier change"
                    disabled={!canStepEarlier}
                    onClick={() => {
                      step(-1);
                    }}
                  />
                  <span>
                    {version
                      ? `${version.before} → ${version.after}`
                      : `${String(index + 1)} / ${String(changes.length)}`}
                  </span>
                  <IconButton
                    ref={later}
                    className={styles.step}
                    size="sm"
                    icon={ChevronRight}
                    label="Later change"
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
          data-prose=""
        >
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

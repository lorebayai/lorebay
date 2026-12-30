"use client";

import { useTranslations } from "#translator";
import { ArrowUp, ChevronRight } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { HarnessLogo } from "../../agents/harness-logo";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { blockChanged, type Doc } from "./document";
import { Paper } from "./result-paper";
import css from "./result-reader.module.css";

export type ReadingMode = "whole" | "changes";

export interface FileComment {
  author: string;
  date: string;
  words: string;
}

export interface ReadingNote {
  author: string;
  /** The author's tool, drawn after their name where the label starts with it. */
  harness?: string;
  kind?: "asks";
  label?: string;
  shortLabel?: string;
  quote?: string;
  quotePre?: boolean;
  words?: string;
  reviewLine?: string;
  date?: string;
  age?: string;
  sinceVersion?: number;
}

export interface ReadingPlace {
  fileId: string;
  blockId: string;
  notes: readonly ReadingNote[];
}

export interface ReviewReading {
  /** The file the review opens in. */
  fileId: string;
  /** Every asked passage in document order; the first in `fileId` opens the review. */
  places: readonly ReadingPlace[];
}

export interface ResultReaderProps {
  version: number;
  fileId?: string;
  request?: { id: string; place?: string; token: number };
  phone: boolean;
  /** The review bar shows the agent's line, so no note repeats it. */
  lineInBar?: boolean;
  footer?: ReactNode;
  warning?: (fileId: string) => ReactNode;
  renderAuthor?: (author: string) => ReactNode;
  documents: readonly Doc[];
  reading?: ReviewReading;
  /** Draws the Changes and Whole file switch above the text. */
  modeControl?: boolean;
  /** Hides the "Read from the start" action inside a clipped phone preview. */
  hideStartButton?: boolean;
  mode?: ReadingMode;
  onModeChange?: (mode: ReadingMode) => void;
  onWhenAppeared?: (blockId: string) => void;
}

function Note({
  author,
  title,
  age,
  number,
  children,
  details,
  renderAuthor,
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  author: string;
  title?: ReactNode;
  age?: string;
  number?: number;
  children?: ReactNode;
  details?: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className={css.note}>
      {renderAuthor?.(author)}
      <div className={css.noteBody}>
        <div className={css.noteLine}>
          <div className={css.noteText}>
            {(title || number !== undefined) && (
              <div className={css.noteHead}>
                <strong>
                  <bdi>{title}</bdi>
                  {age && (
                    <span className={css.age}>
                      {" "}
                      · <bdi>{age}</bdi>
                    </span>
                  )}
                </strong>
                {number !== undefined && (
                  <span className={css.askNumber} aria-hidden="true">
                    {number}
                  </span>
                )}
              </div>
            )}
            {children}
          </div>
          {details && (
            <button
              type="button"
              className={css.noteToggle}
              aria-expanded={open}
              aria-label={typeof title === "string" ? title : author}
              onClick={() => {
                setOpen((current) => !current);
              }}
            >
              <ChevronRight size={14} aria-hidden="true" />
            </button>
          )}
        </div>
        {details && open && <div className={css.noteDetails}>{details}</div>}
      </div>
    </div>
  );
}

function authorTag(author: string, harness?: string) {
  return (
    <bdi>
      {author}
      {harness && (
        <span className={css.tool}>
          {/* A word joiner keeps the logo off a line of its own. */}
          {"\u2060"}
          <HarnessLogo
            harness={harness}
            namedBy={author}
            presentation="nested"
          />
        </span>
      )}
    </bdi>
  );
}

function byline(label: string, author: string, harness?: string) {
  if (!harness || !label.startsWith(author)) return label;
  return (
    <>
      {authorTag(author, harness)}
      {label.slice(author.length)}
    </>
  );
}

export function PassageNotes({
  notes,
  version,
  number,
  tools,
  renderAuthor,
  useReviewLine,
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  notes: readonly ReadingNote[];
  version: number;
  number?: number;
  tools?: ReactNode;
  useReviewLine?: boolean;
}) {
  const t = useTranslations();
  const items = notes.filter(
    ({ sinceVersion }) => !sinceVersion || sinceVersion <= version,
  );
  return (
    <div className={css.notes}>
      {items.map(
        (
          {
            author,
            harness,
            kind,
            label,
            shortLabel,
            quote,
            quotePre,
            words,
            reviewLine,
            date,
            age,
          },
          index,
        ) => {
          const asked = Boolean(useReviewLine && reviewLine);
          const displayWords = asked ? reviewLine : words;
          const displayDate = asked ? undefined : date;
          const displayAge = asked ? undefined : age;
          const title = asked
            ? t.rich("ui.tasks.resultReader.asksYou", {
                author,
                v: () => authorTag(author, harness),
              })
            : kind === "asks"
              ? t.rich("ui.tasks.resultReader.asks", {
                  author,
                  v: () => authorTag(author, harness),
                })
              : label &&
                (shortLabel ? (
                  <>
                    <span className={css.fullLabel}>
                      {byline(label, author, harness)}
                    </span>
                    <span className={css.shortLabel}>
                      {byline(shortLabel, author, harness)}
                    </span>
                  </>
                ) : (
                  byline(label, author, harness)
                ));
          const noteDetails =
            displayDate || (index === 0 && tools) ? (
              <>
                {displayDate && <small>{displayDate}</small>}
                {index === 0 && tools}
              </>
            ) : undefined;
          return (
            <Note
              key={index}
              author={author}
              renderAuthor={renderAuthor}
              age={displayAge}
              number={index === 0 ? number : undefined}
              title={title}
              details={noteDetails}
            >
              {quote && (
                <span className={css.quote} data-pre={quotePre || undefined}>
                  {quote}
                </span>
              )}
              {displayWords && <q>{displayWords}</q>}
            </Note>
          );
        },
      )}
    </div>
  );
}

export function ResultReader({
  version,
  fileId,
  request,
  phone,
  lineInBar,
  footer,
  warning,
  renderAuthor,
  documents,
  reading,
  modeControl = true,
  hideStartButton = false,
  mode: controlledMode,
  onModeChange,
  onWhenAppeared,
}: ResultReaderProps) {
  const t = useTranslations();
  const [pickedMode, setPickedMode] = useState<{
    version: number;
    mode: ReadingMode;
  }>();
  const [beginning, setBeginning] = useState<{
    token?: number;
    fileId: string;
    mode: ReadingMode;
  }>();
  const viewer = useRef<HTMLElement>(null);
  const revealEarlier = useRef(false);
  const honoredRequest = useRef<number | undefined>(undefined);
  const readingDocument = documents.find(({ id }) => id === reading?.fileId);
  const doc =
    fileId === undefined
      ? (readingDocument ?? documents[0])
      : documents.find(({ id }) => id === fileId);
  const comparable = Boolean(doc) && !doc?.singleVersion;
  const mode = !comparable
    ? "whole"
    : (controlledMode ??
      (pickedMode?.version === version
        ? pickedMode.mode
        : version > 1
          ? "changes"
          : "whole"));
  const fileWarning = doc && warning?.(doc.id);
  const changes = version > 1 && mode === "changes" && comparable;
  const unchanged = changes && !doc?.pages.flat().some(blockChanged);
  const places =
    reading?.places.filter((place) => place.fileId === doc?.id) ?? [];
  const asked = (blockId: string) =>
    places.findIndex((place) => place.blockId === blockId);
  const openingPlace =
    doc?.id === request?.id && request?.place
      ? request.place
      : places[0]?.blockId;
  const requestedPlace = doc?.id === request?.id ? request?.place : undefined;
  const fromStart =
    beginning?.token === request?.token &&
    beginning?.fileId === doc?.id &&
    beginning?.mode === mode;
  const start = !changes && !fromStart ? openingPlace : undefined;

  function numberOf(blockId: string) {
    const index = reading?.places.findIndex(
      (place) => place.fileId === doc?.id && place.blockId === blockId,
    );
    return index === undefined || index < 0 ? undefined : index + 1;
  }

  useLayoutEffect(() => {
    if (!revealEarlier.current) return;
    revealEarlier.current = false;
    viewer.current?.focus({ preventScroll: true });
  });

  useLayoutEffect(() => {
    if (
      !request ||
      request.id !== doc?.id ||
      honoredRequest.current === request.token
    )
      return;
    honoredRequest.current = request.token;
    const place =
      requestedPlace &&
      viewer.current?.querySelector<HTMLElement>(
        `[data-block="${CSS.escape(requestedPlace)}"]`,
      );
    if (place) {
      const target =
        place.querySelector<HTMLElement>("[data-block-passage]") ?? place;
      target.scrollIntoView({ block: "nearest", behavior: "instant" });
      target.focus({ preventScroll: true });
      return;
    }
    viewer.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
    viewer.current?.focus({ preventScroll: true });
  }, [request, doc?.id, requestedPlace]);

  function changeMode(next: ReadingMode) {
    if (onModeChange) onModeChange(next);
    else setPickedMode({ version, mode: next });
  }

  if (!doc) {
    return (
      <section
        className={css.empty}
        aria-label={t("ui.tasks.resultReader.regionLabel")}
      >
        <h2>
          {t(
            fileId === undefined
              ? "ui.tasks.resultReader.noFiles"
              : "ui.tasks.resultReader.fileUnavailable",
          )}
        </h2>
        {footer}
      </section>
    );
  }

  return (
    <section
      ref={viewer}
      className={css.viewer}
      data-review-reader=""
      data-file-warning={Boolean(fileWarning) || undefined}
      data-phone={phone || undefined}
      aria-label={doc.name}
      tabIndex={-1}
    >
      {modeControl && version > 1 && comparable && (
        <div className={css.bar}>
          <SegmentedControl
            className={css.modes}
            aria-label={t("ui.tasks.resultReader.readingMode")}
            value={mode}
            onValueChange={(value) => {
              if (value === "changes" || value === "whole") changeMode(value);
            }}
          >
            <SegmentedControlItem className={css.modeItem} value="changes">
              {t("ui.tasks.resultReader.changes")}
            </SegmentedControlItem>
            <SegmentedControlItem className={css.modeItem} value="whole">
              {t("ui.tasks.resultReader.wholeFile")}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      {fileWarning && <div className={css.fileWarning}>{fileWarning}</div>}
      {unchanged && (
        <p className={css.same}>
          {t("ui.tasks.resultReader.unchanged", { version: version - 1 })}
        </p>
      )}
      {start && !hideStartButton && (
        <div className={css.documentActions}>
          <Button
            size={phone ? "touch" : "lg"}
            variant="ghost"
            leadingIcon={ArrowUp}
            onClick={() => {
              revealEarlier.current = true;
              setBeginning({ token: request?.token, fileId: doc.id, mode });
            }}
          >
            {t("ui.tasks.resultReader.readFromStart")}
          </Button>
        </div>
      )}
      <Paper
        key={`${doc.id}-${mode}`}
        doc={doc}
        version={version}
        continuous
        folded={changes && !unchanged}
        from={start}
        phonePassage={phone}
        focusId={requestedPlace}
        keep={({ id }) => id === requestedPlace || asked(id) >= 0}
        marked={({ id }) => asked(id) >= 0}
        askNumber={({ id }) => numberOf(id)}
        aside={
          places.length
            ? (block) => {
                const place = places[asked(block.id)];
                if (!place) return null;
                return (
                  <PassageNotes
                    renderAuthor={renderAuthor}
                    notes={place.notes}
                    version={version}
                    number={numberOf(block.id)}
                    useReviewLine={!lineInBar}
                    tools={
                      onWhenAppeared &&
                      block.kind === "answer" && (
                        <Button
                          variant="ghost"
                          size={phone ? "touch" : "md"}
                          className={css.when}
                          onClick={() => {
                            onWhenAppeared(block.id);
                          }}
                        >
                          {t("ui.tasks.resultReader.whenAppeared")}
                        </Button>
                      )
                    }
                  />
                );
              }
            : undefined
        }
        after={footer}
      />
    </section>
  );
}

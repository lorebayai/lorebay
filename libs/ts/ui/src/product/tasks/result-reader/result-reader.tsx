"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { ArrowUp } from "lucide-react";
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
  label?: string;
  ask?: "asks" | "asksYou";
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
  date,
  renderAuthor,
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  author: string;
  title?: ReactNode;
  age?: string;
  number?: number;
  children?: ReactNode;
  date?: string;
}) {
  const format = useFormats();
  return (
    <div className={css.note}>
      {renderAuthor?.(author)}
      <div>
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
                {format.number(number)}
              </span>
            )}
          </div>
        )}
        {children}
        {date && <small>{date}</small>}
      </div>
    </div>
  );
}

function NoteAuthor({
  author,
  harness,
}: Pick<ReadingNote, "author" | "harness">) {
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
      <NoteAuthor author={author} harness={harness} />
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
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  notes: readonly ReadingNote[];
  version: number;
  number?: number;
  tools?: ReactNode;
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
            label,
            shortLabel,
            ask,
            quote,
            quotePre,
            words,
            date,
            age,
          },
          index,
        ) => (
          <Note
            key={index}
            author={author}
            renderAuthor={renderAuthor}
            age={age}
            number={index === 0 ? number : undefined}
            title={
              ask
                ? t.rich("ui.tasks.reader.ask", {
                    ask,
                    author: () => (
                      <NoteAuthor author={author} harness={harness} />
                    ),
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
                  ))
            }
            date={date}
          >
            {quote && (
              <span className={css.quote} data-pre={quotePre || undefined}>
                {quote}
              </span>
            )}
            {words && <q>{words}</q>}
            {index === 0 && tools}
          </Note>
        ),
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

  function focusPlace(blockId: string): ReadingPlace | undefined {
    const place = places[asked(blockId)];
    if (!place || lineInBar) return place;
    return {
      ...place,
      notes: place.notes.map((note) =>
        note.reviewLine
          ? {
              ...note,
              ask: "asksYou",
              words: note.reviewLine,
              date: undefined,
              age: undefined,
            }
          : note,
      ),
    };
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
      <section className={css.empty} aria-label={t("ui.tasks.reader.result")}>
        <h2>
          {fileId === undefined
            ? t("ui.tasks.reader.noFiles")
            : t("ui.tasks.reader.fileUnavailable")}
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
      aria-label={`\u2068${doc.name}\u2069`}
      tabIndex={-1}
    >
      {modeControl && version > 1 && comparable && (
        <div className={css.bar}>
          <SegmentedControl
            className={css.modes}
            aria-label={t("ui.tasks.reader.readingMode")}
            value={mode}
            onValueChange={(value) => {
              if (value === "changes" || value === "whole") changeMode(value);
            }}
          >
            <SegmentedControlItem className={css.modeItem} value="changes">
              {t("ui.tasks.reader.changes")}
            </SegmentedControlItem>
            <SegmentedControlItem className={css.modeItem} value="whole">
              {t("ui.tasks.reader.whole")}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      {fileWarning && <div className={css.fileWarning}>{fileWarning}</div>}
      {unchanged && (
        <p className={css.same}>
          {t("ui.tasks.reader.unchanged", { version: version - 1 })}
        </p>
      )}
      {start && (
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
            {t("ui.tasks.reader.readFromStart")}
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
                const place = focusPlace(block.id);
                if (!place) return null;
                return (
                  <PassageNotes
                    renderAuthor={renderAuthor}
                    notes={place.notes}
                    version={version}
                    number={numberOf(block.id)}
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
                          {t("ui.tasks.reader.appeared")}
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

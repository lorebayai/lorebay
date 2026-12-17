"use client";

import { Button } from "../../../primitives/button";
import { CommentThread } from "../../comments/comment-thread";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "../../../primitives/select";
import { ArrowDown, ArrowUp, Ellipsis } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { blockChanged, type Doc } from "./document";
import { observeBlockScrollEdges } from "../../../styles/scroll-edges";
import { Paper } from "./result-paper";
import css from "./result-reader.module.css";

type ReadingMode = "whole" | "changes";

export interface FileComment {
  author: string;
  date: string;
  words: string;
}

export interface ReadingNote {
  author: string;
  label?: string;
  shortLabel?: string;
  words?: string;
  reviewLine?: string;
  date?: string;
  sinceVersion?: number;
}

interface ReadingPlace {
  blockId: string;
  notes: readonly ReadingNote[];
}

export interface ReviewReading {
  fileId: string;
  first: ReadingPlace;
  next?: ReadingPlace & { label: string; shortLabel?: string };
}

export interface ResultReaderProps {
  version: number;
  fileId?: string;
  onFileChange: (id: string) => void;
  request?: { id: string; place?: string; token: number };
  phone: boolean;
  constrained?: boolean;
  historyBelow?: boolean;
  getBottomBoundary?: (reader: HTMLElement) => Element | null | undefined;
  reviewActive?: boolean;
  footer?: ReactNode;
  warning?: (fileId: string) => ReactNode;
  renderAuthor?: (author: string) => ReactNode;
  renderName?: (label: string) => ReactNode;
  documents: readonly Doc[];
  reading?: ReviewReading;
  compact?: boolean;
  showComments?: boolean;
  onShowComments?: (open: boolean) => void;
  fileComments?: readonly FileComment[];
  onWhenAppeared?: (blockId: string) => void;
}

function Note({
  author,
  title,
  children,
  date,
  renderAuthor,
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  author: string;
  title?: ReactNode;
  children?: ReactNode;
  date?: string;
}) {
  return (
    <div className={css.note}>
      {renderAuthor?.(author)}
      <div>
        {title && <strong>{title}</strong>}
        {children}
        {date && <small>{date}</small>}
      </div>
    </div>
  );
}

export function PassageNotes({
  notes,
  version,
  tools,
  next,
  comments = [],
  renderAuthor,
  renderName = (label) => label,
}: {
  renderAuthor?: ResultReaderProps["renderAuthor"];
  renderName?: ResultReaderProps["renderName"];
  notes: readonly ReadingNote[];
  version: number;
  tools?: ReactNode;
  next?: ReactNode;
  comments?: readonly FileComment[];
}) {
  const items = notes
    .filter(({ sinceVersion }) => !sinceVersion || sinceVersion <= version)
    .map(({ author, label, shortLabel, words, date }, index) => (
      <Note
        key={index}
        author={author}
        renderAuthor={renderAuthor}
        title={
          label &&
          (shortLabel ? (
            <>
              <span className={css.fullLabel}>{renderName(label)}</span>
              <span className={css.shortLabel}>{renderName(shortLabel)}</span>
            </>
          ) : (
            renderName(label)
          ))
        }
        date={date}
      >
        {words && <q>{words}</q>}
      </Note>
    ));
  return (
    <div className={css.notes}>
      {comments.length > 0 && (
        <section className={css.thread} aria-label="Comments on this passage">
          <h4>Comments on this passage</h4>
          <CommentThread
            variant="embedded"
            comments={comments.map(({ author, date, words }, index) => ({
              id: `file-comment-${String(index)}`,
              author: { id: author, name: author },
              age: date,
              text: words,
            }))}
          />
        </section>
      )}
      {items[0]}
      {tools}
      {items.slice(1)}
      {next}
    </div>
  );
}

function PassageActions({
  title,
  phone,
  onWhen,
}: {
  title: string;
  phone: boolean;
  onWhen: () => void;
}) {
  return (
    <div className={css.passageActions}>
      <Button variant="ghost" size="lg" className={css.when} onClick={onWhen}>
        When did this appear?
      </Button>
      <Menu presentation={phone ? "sheet" : "popover"}>
        <MenuTrigger
          render={
            <IconButton
              icon={Ellipsis}
              label={`More for ${title}`}
              variant="ghost"
            />
          }
        />
        <MenuContent align="end" variant={phone ? "actions" : "compact"}>
          <MenuItem onSelect={onWhen}>When did this appear?</MenuItem>
        </MenuContent>
      </Menu>
    </div>
  );
}

function FilePicker({
  items,
  current,
  onChange,
}: {
  items: readonly Doc[];
  current: Doc;
  onChange: (id: string) => void;
}) {
  if (items.length === 1) {
    return <span className={css.fileName}>{current.title}</span>;
  }
  return (
    <>
      <div className={css.files} role="group" aria-label="Open file">
        {items.map((item) => (
          <button
            key={item.id}
            type="button"
            aria-pressed={item.id === current.id}
            onClick={() => {
              onChange(item.id);
            }}
          >
            {item.title}
          </button>
        ))}
      </div>
      <div className={css.filePick}>
        <Select
          value={current.id}
          onValueChange={(value) => {
            if (typeof value === "string") onChange(value);
          }}
        >
          <SelectTrigger
            className={css.fileTrigger}
            aria-label={`Open file · ${current.title}`}
          >
            <SelectValue>{current.title}</SelectValue>
          </SelectTrigger>
          <SelectContent>
            <SelectList>
              {items.map(({ id, title }) => (
                <SelectItem key={id} value={id}>
                  {title}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
      </div>
    </>
  );
}

// Wide readers set the notes beside their passage, so the control lengthens its block only where the notes outrun the passage.
function heightControlAdds(control: HTMLElement, heading: Element) {
  const block = control.closest("[data-block]");
  if (
    !block ||
    block.contains(heading) ||
    !(block.compareDocumentPosition(heading) & Node.DOCUMENT_POSITION_FOLLOWING)
  )
    return 0;
  const bottom = (part: Element) =>
    part.getBoundingClientRect().bottom +
    (parseFloat(getComputedStyle(part).marginBlockEnd) || 0);
  const parts = Array.from(block.children);
  const notes = parts.find((part) => part.contains(control));
  if (!notes) return 0;
  const passage = Math.max(
    ...parts.filter((part) => part !== notes).map(bottom),
  );
  const above = control.previousElementSibling;
  const own =
    control.getBoundingClientRect().bottom -
    (above
      ? above.getBoundingClientRect().bottom
      : (control.parentElement ?? control).getBoundingClientRect().top);
  return Math.min(own, Math.max(0, bottom(notes) - passage));
}

function readAt(scroller: HTMLElement, place: HTMLElement) {
  const origin = scroller.getBoundingClientRect().top - scroller.scrollTop;
  const top = (part: HTMLElement) =>
    part.getBoundingClientRect().top - origin - 8;
  const limit = scroller.scrollHeight - scroller.clientHeight;
  const start =
    top(place) <= limit
      ? place
      : Array.from(
          scroller.querySelectorAll<HTMLElement>(
            "[data-block], [data-reader-fold]",
          ),
        ).findLast((part) => top(part) <= limit);
  scroller.scrollTop = start ? Math.max(0, top(start)) : 0;
}

export function ResultReader({
  version,
  fileId,
  onFileChange,
  request,
  phone,
  constrained,
  historyBelow,
  getBottomBoundary,
  reviewActive,
  footer,
  warning,
  renderAuthor,
  renderName,
  documents,
  reading,
  compact,
  showComments,
  onShowComments,
  fileComments = [],
  onWhenAppeared,
}: ResultReaderProps) {
  const [pickedMode, setPickedMode] = useState<{
    version: ResultReaderProps["version"];
    mode: ReadingMode;
  }>();
  const [beginning, setBeginning] = useState<{
    token?: number;
    fileId: string;
  }>();
  const viewer = useRef<HTMLElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const revealEarlier = useRef(false);
  const honoredRequest = useRef<number | undefined>(undefined);
  const [nextInView, setNextInView] = useState(false);
  const nextButton = useRef<HTMLButtonElement>(null);
  const narrow = phone || compact || constrained;
  const mode =
    pickedMode?.version === version
      ? pickedMode.mode
      : version > 1
        ? "changes"
        : "whole";
  const readingDocument = documents.find(({ id }) => id === reading?.fileId);
  const selectedDocument =
    fileId === undefined
      ? (readingDocument ?? documents[0])
      : documents.find(({ id }) => id === fileId);
  const doc =
    selectedDocument && showComments
      ? (readingDocument ?? selectedDocument)
      : selectedDocument;
  const hasDocument = doc !== undefined;
  const visibleFile = doc?.id;
  const fileWarning = doc && warning?.(doc.id);
  const fromStart =
    beginning?.token === request?.token && beginning?.fileId === doc?.id;
  const changes = version > 1 && mode === "changes";
  const unchanged = changes && !doc?.pages.flat().some(blockChanged);
  const focus = reading?.fileId === doc?.id ? reading : undefined;
  const firstPlace = focus?.first.blockId;
  const nextPlace = focus?.next?.blockId;
  const requestedPlace = doc?.id === request?.id ? request?.place : undefined;
  const openingPlace = requestedPlace ?? firstPlace;
  const start = narrow && !fromStart ? openingPlace : undefined;
  const canComment = Boolean(focus) && fileComments.length > 0;

  function focusPlace(blockId: string) {
    const place =
      focus?.first.blockId === blockId
        ? focus.first
        : focus?.next?.blockId === blockId
          ? focus.next
          : undefined;
    if (!place || reviewActive) return place;
    return {
      ...place,
      notes: place.notes.map((note) =>
        note.reviewLine
          ? {
              ...note,
              label: `${note.author} asks you:`,
              words: note.reviewLine,
              date: undefined,
            }
          : note,
      ),
    };
  }

  function findPlace(id: string) {
    return scroller.current?.querySelector<HTMLElement>(
      `[data-block="${CSS.escape(id)}"]`,
    );
  }

  function jump(id: string) {
    const place = findPlace(id);
    if (!place) return;
    place.focus({ preventScroll: true });
    if (narrow || !scroller.current) {
      place.scrollIntoView({ block: "start", behavior: "instant" });
    } else readAt(scroller.current, place);
  }

  useLayoutEffect(() => {
    const element = viewer.current;
    if (!hasDocument || !element || narrow) return;
    const isFixed = () => {
      let node: HTMLElement | null = element;
      while (node) {
        if (getComputedStyle(node).position === "fixed") return true;
        node = node.parentElement;
      }
      return false;
    };
    const fit = () => {
      const top =
        element.getBoundingClientRect().top + (isFixed() ? 0 : window.scrollY);
      const bottomSpace = 41 + (historyBelow ? 69 : 0);
      const room = `${String(Math.max(330, window.innerHeight - top - bottomSpace))}px`;
      element.style.maxBlockSize = room;
      element.style.blockSize = changes ? "" : room;
    };
    fit();
    window.addEventListener("resize", fit);
    const resize = new ResizeObserver(fit);
    resize.observe(document.documentElement);
    if (element.parentElement) resize.observe(element.parentElement);
    const intersection = new IntersectionObserver(fit, { threshold: [0, 1] });
    intersection.observe(element);
    const dialog = element.closest("[role='dialog']");
    dialog?.addEventListener("transitionend", fit);
    dialog?.addEventListener("animationend", fit);
    return () => {
      element.style.maxBlockSize = "";
      element.style.blockSize = "";
      window.removeEventListener("resize", fit);
      resize.disconnect();
      intersection.disconnect();
      dialog?.removeEventListener("transitionend", fit);
      dialog?.removeEventListener("animationend", fit);
    };
  }, [narrow, changes, historyBelow, hasDocument]);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!hasDocument || !element || narrow) return;
    return observeBlockScrollEdges(element);
  }, [narrow, hasDocument, mode, visibleFile]);

  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    if (revealEarlier.current) {
      revealEarlier.current = false;
      viewer.current?.focus({ preventScroll: true });
      viewer.current?.scrollIntoView({ block: "start", behavior: "instant" });
    }
    if (narrow || !openingPlace || fromStart) {
      element.scrollTop = 0;
      return;
    }
    const place = element.querySelector<HTMLElement>(
      `[data-block="${CSS.escape(openingPlace)}"]`,
    );
    if (place) readAt(element, place);
    else element.scrollTop = 0;
  }, [narrow, openingPlace, fromStart, mode, visibleFile]);

  const priorComments = useRef(showComments);
  useLayoutEffect(() => {
    const opened = showComments && !priorComments.current;
    priorComments.current = showComments;
    if (opened && firstPlace && scroller.current) {
      const place = scroller.current.querySelector<HTMLElement>(
        `[data-block="${CSS.escape(firstPlace)}"]`,
      );
      if (!place) return;
      if (narrow)
        place.scrollIntoView({ block: "nearest", behavior: "instant" });
      else readAt(scroller.current, place);
    }
  }, [showComments, firstPlace, narrow]);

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
      scroller.current?.querySelector<HTMLElement>(
        `[data-block="${CSS.escape(requestedPlace)}"]`,
      );
    if (place) {
      place.scrollIntoView({ block: "nearest", behavior: "instant" });
      place.focus({ preventScroll: true });
      return;
    }
    viewer.current?.scrollIntoView({ block: "nearest", behavior: "instant" });
    scroller.current?.focus({ preventScroll: true });
  }, [request, doc?.id, requestedPlace]);

  useLayoutEffect(() => {
    const canvas = scroller.current;
    if (!canvas || !nextPlace) return;
    const place = canvas.querySelector<HTMLElement>(
      `[data-block="${CSS.escape(nextPlace)}"] :is(h3, h4)`,
    );
    if (!place) return;
    let frame = 0;
    const boundary = getBottomBoundary?.(canvas);
    const measure = () => {
      const box = place.getBoundingClientRect();
      // A shown control can push the heading into view and so hide itself; judging the heading without it stops that loop.
      const shift = nextButton.current
        ? heightControlAdds(nextButton.current, place)
        : 0;
      const bottom = Math.min(
        window.innerHeight,
        boundary?.getBoundingClientRect().top ?? Infinity,
      );
      let start = 0;
      let end = bottom;
      for (
        let ancestor = place.parentElement;
        ancestor;
        ancestor = ancestor.parentElement
      ) {
        if (ancestor === document.body || ancestor === document.documentElement)
          break;
        if (getComputedStyle(ancestor).overflowY === "visible") continue;
        const bounds = ancestor.getBoundingClientRect();
        start = Math.max(start, bounds.top);
        end = Math.min(end, bounds.bottom);
      }
      setNextInView(box.top - shift >= start && box.bottom - shift + 8 <= end);
    };
    const queue = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    };
    measure();
    const observer = new IntersectionObserver(queue, { threshold: [0, 1] });
    observer.observe(place);
    const size = new ResizeObserver(queue);
    size.observe(canvas);
    if (boundary) size.observe(boundary);
    window.addEventListener("scroll", queue, true);
    window.addEventListener("resize", queue);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      size.disconnect();
      window.removeEventListener("scroll", queue, true);
      window.removeEventListener("resize", queue);
    };
  }, [nextPlace, mode, visibleFile, start, showComments, getBottomBoundary]);

  const nextPassage = focus?.next;
  const nextControl =
    nextPassage && !nextInView ? (
      <button
        ref={nextButton}
        type="button"
        className={css.next}
        aria-label={nextPassage.label}
        onClick={() => {
          jump(nextPassage.blockId);
        }}
      >
        {phone
          ? (nextPassage.shortLabel ??
            nextPassage.label.replace(/^Go to /i, ""))
          : nextPassage.label}
        <Icon icon={ArrowDown} />
      </button>
    ) : undefined;

  if (!doc) {
    return (
      <section className={css.empty} aria-label="Result">
        <h2>{fileId === undefined ? "No files" : "File unavailable"}</h2>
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
      data-narrow={narrow || undefined}
      data-phone={phone || undefined}
      aria-label={doc.name}
      tabIndex={-1}
    >
      <div className={css.bar}>
        <FilePicker
          items={documents}
          current={doc}
          onChange={(next) => {
            onFileChange(next);
            setBeginning(undefined);
            if (showComments) onShowComments?.(false);
          }}
        />
        {version > 1 && (
          <SegmentedControl
            className={css.modes}
            aria-label="Reading mode"
            value={mode}
            onValueChange={(value) => {
              if (value !== "changes" && value !== "whole") return;
              setPickedMode({ version, mode: value });
              setBeginning(
                value === "whole"
                  ? { token: request?.token, fileId: doc.id }
                  : undefined,
              );
            }}
          >
            <SegmentedControlItem className={css.modeItem} value="changes">
              Changes
            </SegmentedControlItem>
            <SegmentedControlItem className={css.modeItem} value="whole">
              Whole file
            </SegmentedControlItem>
          </SegmentedControl>
        )}
        {phone && nextControl}
      </div>
      {fileWarning && <div className={css.fileWarning}>{fileWarning}</div>}
      <div
        ref={scroller}
        className={css.scroller}
        role="region"
        aria-label={`${doc.title} text`}
        tabIndex={narrow ? -1 : 0}
      >
        {unchanged && (
          <p className={css.same}>Nothing changed from version {version - 1}</p>
        )}
        <Paper
          key={`${doc.id}-${mode}`}
          doc={doc}
          version={version}
          folded={changes && !unchanged}
          from={start}
          phonePassage={phone}
          focusId={requestedPlace}
          keep={({ id }) => id === requestedPlace || Boolean(focusPlace(id))}
          marked={({ id }) => !changes && Boolean(focusPlace(id))}
          aside={
            focus
              ? (block) => {
                  const { id } = block;
                  const place = focusPlace(id);
                  if (!place) return null;
                  return (
                    <PassageNotes
                      renderAuthor={renderAuthor}
                      renderName={renderName}
                      notes={place.notes}
                      version={version}
                      tools={
                        onWhenAppeared &&
                        block.kind === "answer" && (
                          <PassageActions
                            title={`answer ${String(block.n)}`}
                            phone={phone}
                            onWhen={() => {
                              onWhenAppeared(id);
                            }}
                          />
                        )
                      }
                      next={
                        !phone && id === firstPlace ? nextControl : undefined
                      }
                      comments={
                        canComment && showComments && id === firstPlace
                          ? fileComments
                          : []
                      }
                    />
                  );
                }
              : undefined
          }
          after={
            <>
              {footer}
              {start && (
                <div className={css.documentActions}>
                  <Button
                    size={phone ? "touch" : "lg"}
                    variant="ghost"
                    leadingIcon={ArrowUp}
                    onClick={() => {
                      revealEarlier.current = true;
                      setBeginning({ token: request?.token, fileId: doc.id });
                    }}
                  >
                    {changes ? "Earlier changes" : "Read from the start"}
                  </Button>
                </div>
              )}
            </>
          }
        />
      </div>
    </section>
  );
}

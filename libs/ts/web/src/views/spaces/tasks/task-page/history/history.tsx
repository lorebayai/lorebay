import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../../../../../shell/copy-text";
import {
  allowedRouteHref,
  sceneRouteHref,
} from "../../../../../shell/route-navigation";
import { Button } from "@lorebay/ui/button";
import { Byline } from "@lorebay/ui/byline";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { revealItem, showScrollEdges } from "@lorebay/ui/scroll-edges";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  ArrowLeft,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Ellipsis,
} from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { Mark, Name, StepsLine, useTaskActor } from "../frame";
import { blockChanged, Paper } from "@lorebay/ui/result-reader";
import { PriorVerdict } from "../prior-verdict";
import type { TaskView } from "../use-task";
import css from "./history.module.css";

interface HistoryRecord {
  id: string;
  title: string;
  words: string;
  author: string;
  harness?: string;
  blockIds?: readonly string[];
  after?: string;
}

export interface HistoryChapter {
  number: number;
  headline: string;
  when: string;
  dateTime: string;
  author: string;
  harness?: string;
  path?: string;
  href?: string;
  /** Markdown. */
  body?: string;
  steps?: { done: number; of: number };
  records?: readonly HistoryRecord[];
  version?: number;
}

export interface HistoryPage {
  total: number;
  hasMore: boolean;
  loading: boolean;
  error?: string;
  onMore: () => void;
}

export interface HistoryRequest {
  chapter: number;
  token: number;
}

interface SnapshotSlot {
  first: number;
  latest: HistoryRecord;
  current?: { number: number; record: HistoryRecord };
  blockIds: Set<string>;
}

function snapshotAt(chapters: readonly HistoryChapter[], active: number) {
  const slots = new Map<string, SnapshotSlot>();
  for (const { number, records = [] } of chapters) {
    for (const record of records) {
      const slot = slots.get(record.id) ?? {
        first: number,
        latest: record,
        blockIds: new Set<string>(),
      };
      slot.latest = record;
      for (const place of record.blockIds ?? []) slot.blockIds.add(place);
      if (number <= active) slot.current = { number, record };
      slots.set(record.id, slot);
    }
  }
  return [...slots.values()];
}

function Author({
  name,
  harness,
  words,
}: {
  name: string;
  harness?: string;
  words: string;
}) {
  return (
    <span className={css.author}>
      <Mark name={name} />
      <span>
        <Name name={name} harness={harness} /> {words}
      </span>
    </span>
  );
}

function CheckpointByline({ chapter }: { chapter: HistoryChapter }) {
  const actor = useTaskActor(chapter.author);
  return (
    <div aria-live="polite">
      <Byline
        author={{
          ...actor,
          name: chapter.author,
          harness: chapter.harness,
          date: chapter.when,
          isoDate: chapter.dateTime,
        }}
        provenance={[]}
      />
    </div>
  );
}

function Checkpoint({ chapter }: { chapter: HistoryChapter }) {
  const { author, body, steps } = chapter;
  if (!body && !steps) return null;
  return (
    <div className={css.snapshot}>
      {steps && <StepsLine agent={author} done={steps.done} total={steps.of} />}
      {body && (
        <MarkdownView
          markdown={body}
          variant="compact"
          headingLevel={3}
          topDepth="first"
        />
      )}
    </div>
  );
}

function Slot({ slot, active }: { slot: SnapshotSlot; active: number }) {
  const { latest, current, first } = slot;
  return (
    <div className={css.slot} data-future={!current || undefined}>
      <div className={css.slotMeasure} aria-hidden="true">
        <strong>{latest.title}</strong>
        <p>
          <q>{latest.words}</q>
        </p>
        <Author
          name={latest.author}
          harness={latest.harness}
          words="added this"
        />
      </div>
      <div className={css.slotBody}>
        <strong>{current?.record.title ?? latest.title}</strong>
        {current ? (
          <>
            <p>
              <q>{current.record.words}</q>
            </p>
            {(current.number === active || current.record.after) && (
              <Author
                name={current.record.author}
                harness={current.record.harness}
                words={
                  current.record.after ??
                  (first === active ? "added this" : "updated this")
                }
              />
            )}
          </>
        ) : (
          <small>Appears later</small>
        )}
      </div>
    </div>
  );
}

function Snapshot({
  view,
  chapter,
  chapters,
}: {
  view: TaskView;
  chapter: HistoryChapter;
  chapters: readonly HistoryChapter[];
}) {
  const reader = useRef<HTMLElement>(null);
  const entry = useRef(
    chapter.records?.find(({ blockIds }) => blockIds?.length)?.blockIds?.[0],
  );
  useLayoutEffect(() => {
    const element = reader.current;
    if (!element) return;
    const fit = () => {
      const top = element.getBoundingClientRect().top + window.scrollY;
      const tail = view.canAct ? 88 : 40;
      element.style.maxBlockSize = `${String(Math.max(240, window.innerHeight - top - tail))}px`;
    };
    fit();
    const start =
      entry.current &&
      element.querySelector<HTMLElement>(
        `[data-block="${CSS.escape(entry.current)}"]`,
      );
    if (start) {
      const bar =
        element.firstElementChild?.getBoundingClientRect().height ?? 0;
      const target =
        start.querySelector<HTMLElement>("[data-block-passage]") ?? start;
      element.scrollTop =
        target.getBoundingClientRect().top -
        element.getBoundingClientRect().top +
        element.scrollTop -
        bar -
        8;
    }
    window.addEventListener("resize", fit);
    return () => {
      window.removeEventListener("resize", fit);
    };
  }, [view.canAct]);

  const voidedId = view.voidedVerdict?.id;
  const slots = snapshotAt(chapters, chapter.number).filter(
    ({ latest }) => voidedId === undefined || latest.id !== voidedId,
  );
  const document =
    view.scene.kind === "result"
      ? view.documents.find((item) => item.id === view.reading?.fileId)
      : undefined;

  if (!document)
    return (
      <div className={css.snapshot}>
        {slots.map((slot) => (
          <Slot key={slot.latest.id} slot={slot} active={chapter.number} />
        ))}
      </div>
    );

  const documentSlot = slots.find(({ latest }) => latest.id === document.id);
  const firstAppearance = documentSlot?.first;
  const loose = slots.filter(
    ({ latest, blockIds }) => latest.id !== document.id && !blockIds.size,
  );
  const version = chapter.version ?? view.version;
  const changed = new Set(
    document.pages
      .flat()
      .filter(blockChanged)
      .map(({ id }) => id),
  );
  return (
    <section
      ref={reader}
      className={css.document}
      aria-label={document.title}
      tabIndex={0}
    >
      <div className={css.documentBar}>
        <strong>{document.title}</strong>
        <span>Version {version}</span>
      </div>
      {!documentSlot?.current && documentSlot ? (
        <div className={css.snapshot}>
          <Slot slot={documentSlot} active={chapter.number} />
        </div>
      ) : (
        <Paper
          doc={document}
          version={version}
          aside={({ id }) => {
            const anchored = slots.filter(
              (slot) => slot !== documentSlot && slot.blockIds.has(id),
            );
            const credit = documentSlot?.current;
            const edited =
              credit?.number === chapter.number &&
              (credit.record.blockIds?.includes(id) ??
                (version > 1 && changed.has(id)));
            if (!anchored.length && !edited) return null;
            return (
              <div className={css.annotations}>
                {edited && (
                  <Author
                    name={credit.record.author}
                    harness={credit.record.harness}
                    words={
                      firstAppearance === chapter.number
                        ? "added this"
                        : "updated this"
                    }
                  />
                )}
                {anchored.map((slot) => (
                  <Slot
                    key={slot.latest.id}
                    slot={slot}
                    active={chapter.number}
                  />
                ))}
              </div>
            );
          }}
          after={
            loose.length > 0 &&
            loose.map((slot) => (
              <Slot key={slot.latest.id} slot={slot} active={chapter.number} />
            ))
          }
        />
      )}
    </section>
  );
}

function ChapterStrip({
  chapters,
  index,
  phone,
  page,
  onSelect,
}: {
  chapters: readonly HistoryChapter[];
  index: number;
  phone: boolean;
  page?: HistoryPage;
  onSelect: (chapter: number) => void;
}) {
  const track = useRef<HTMLOListElement>(null);
  const nextButton = useRef<HTMLButtonElement>(null);
  const previous = chapters[index - 1];
  const next = chapters[index + 1];
  const more = next ? undefined : page;
  const scrolls = Boolean(page) && !phone;
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useLayoutEffect(() => {
    const list = track.current;
    if (!list || !phone) return;
    const direction = getComputedStyle(list).direction === "rtl" ? -1 : 1;
    list.scrollTo({
      left: direction * list.clientWidth * index,
      behavior: "instant",
    });
    return () => {
      clearTimeout(timer.current);
    };
  }, [phone, index]);

  useLayoutEffect(() => {
    const list = track.current;
    if (!list || !scrolls) return;
    const reveal = () => {
      const current = list.children[index];
      if (current && !list.contains(document.activeElement))
        revealItem(list, current);
      showScrollEdges(list);
    };
    reveal();
    const observer = new ResizeObserver(reveal);
    observer.observe(list);
    return () => {
      observer.disconnect();
    };
  }, [scrolls, index, chapters.length]);

  return (
    <>
      <div className={css.strip} role="group" aria-label="Chapters">
        <IconButton
          className={css.stripArrow}
          icon={ChevronLeft}
          label="Previous chapter"
          disabled={!previous}
          focusableWhenDisabled={Boolean(page)}
          onClick={() => {
            if (previous) onSelect(previous.number);
          }}
        />
        <ol
          className={css.chapters}
          ref={track}
          data-scrolls={scrolls || undefined}
          onFocus={({ currentTarget, target }) => {
            if (scrolls && target.matches(":focus-visible"))
              revealItem(currentTarget, target);
          }}
          onScroll={({ currentTarget: list }) => {
            if (scrolls) showScrollEdges(list);
            if (!phone) return;
            clearTimeout(timer.current);
            timer.current = setTimeout(() => {
              if (!list.clientWidth) return;
              const next = Math.round(
                Math.abs(list.scrollLeft) / list.clientWidth,
              );
              const chapter = chapters[next];
              if (next !== index && chapter) onSelect(chapter.number);
            }, 100);
          }}
        >
          {chapters.map(({ number, headline }, at) => (
            <li key={number}>
              <button
                type="button"
                aria-current={at === index ? "step" : undefined}
                onClick={({ currentTarget }) => {
                  if (scrolls && track.current)
                    revealItem(track.current, currentTarget);
                  onSelect(number);
                }}
              >
                {headline}
              </button>
            </li>
          ))}
        </ol>
        <IconButton
          ref={nextButton}
          className={css.stripArrow}
          icon={ChevronRight}
          label={more?.loading ? "Loading more chapters" : "Next chapter"}
          loading={more?.loading}
          disabled={!next && !more?.hasMore}
          // A page can end on the chapter it opens; native disabling would drop focus.
          focusableWhenDisabled={Boolean(page)}
          onClick={() => {
            if (next) onSelect(next.number);
            else more?.onMore();
          }}
        />
      </div>
      {page && (
        <VisuallyHidden role="status">
          {page.loading && "Loading more chapters"}
        </VisuallyHidden>
      )}
      {more?.error && !more.loading && (
        <OutcomeLine
          outcome={{ kind: "failed", message: more.error }}
          onRetry={() => {
            nextButton.current?.focus({ preventScroll: true });
            more.onMore();
          }}
        />
      )}
    </>
  );
}

export function History({
  view,
  chapters,
  request,
}: {
  view: TaskView;
  chapters?: readonly HistoryChapter[];
  request?: HistoryRequest;
}) {
  const region = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const headingId = useId();
  const active = Boolean(request);
  const opened = useRef(false);

  useLayoutEffect(() => {
    if (request === undefined) {
      opened.current = false;
      return;
    }
    if (opened.current) return;
    opened.current = true;
    if (request.token !== 0) heading.current?.focus({ preventScroll: true });
    heading.current?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [request]);

  const [manual, setManual] = useState<{ link: string; value: string }>();
  const [manualAttempt, setManualAttempt] = useState(0);
  const [manualFollowUp, setManualFollowUp] = useState<string>();
  const [manualFollowUpAttempt, setManualFollowUpAttempt] = useState(0);
  if (!chapters?.length) return null;
  const selected = chapters.findIndex(
    ({ number }) => number === request?.chapter,
  );
  const index = selected < 0 ? chapters.length - 1 : selected;
  const chapter = chapters[index];
  if (!chapter) return null;
  const total = view.historyPage?.total ?? chapters.length;
  if (!active)
    return (
      <button
        type="button"
        className={css.fold}
        data-history-strip=""
        onClick={() => {
          view.openHistory(chapter.number);
        }}
      >
        <span>History</span>
        <span className={css.count}>
          {total} {total === 1 ? "checkpoint" : "checkpoints"}
        </span>
        <Icon icon={ChevronDown} />
      </button>
    );

  const live = sceneRouteHref(
    view.webBase ?? "",
    view,
    "task_live",
    view.taskKey,
  );
  const link = allowedRouteHref(
    view.webBase ?? "",
    view.navigation,
    chapter.href ??
      chapter.path ??
      (live && `${live}?at=${String(chapter.number)}`),
    ["task", "task_live"],
    { spaceId: view.spaceId, params: { key: view.taskKey } },
  );
  const followUpPrompt =
    link &&
    `Start a follow-up from chapter ${String(chapter.number)} of ${view.scene.key} · ${view.scene.title}: ${link}`;
  const { voidedVerdict } = view;
  const voidedEntries = [
    ...(voidedVerdict ? [voidedVerdict] : []),
    ...view.earlierVerdicts.filter(
      (entry) =>
        entry.voidedBy && (!voidedVerdict || entry.id !== voidedVerdict.id),
    ),
  ];
  const shownVoided = voidedEntries.filter((entry) => {
    if (entry.at) {
      const verdictTime = Date.parse(entry.at);
      if (Number.isFinite(verdictTime)) {
        const nextChapter = chapters.find(
          ({ dateTime }) => Date.parse(dateTime) > verdictTime,
        );
        return nextChapter !== undefined && chapter === nextChapter;
      }
    }
    const versioned = chapters.findLast(
      ({ version }) => version === entry.version,
    );
    return versioned !== undefined && chapter === versioned;
  });
  function close() {
    const surrounding = region.current?.closest(
      "[data-task-view], [data-task-panel], main",
    );
    view.closeHistory();
    requestAnimationFrame(() => {
      surrounding
        ?.querySelector<HTMLElement>(
          "[data-review-reader], [data-history-strip]",
        )
        ?.focus();
    });
  }

  return (
    <section
      ref={region}
      className={css.replay}
      data-phone={view.phone || undefined}
      aria-labelledby={headingId}
    >
      <div className={css.header}>
        <Button
          size={view.buttonSize}
          variant="ghost"
          leadingIcon={ArrowLeft}
          onClick={close}
        >
          {view.scene.kind === "result" || view.scene.kind === "delivered"
            ? "Back to the result"
            : "Back to the task"}
        </Button>
        {link && (
          <Menu presentation={view.phone ? "sheet" : "popover"}>
            <MenuTrigger
              render={<IconButton icon={Ellipsis} label="Replay actions" />}
            />
            <MenuContent
              variant={view.phone ? "actions" : "compact"}
              align="end"
            >
              <MenuItem
                onSelect={() => {
                  const absolute = new URL(link, document.baseURI).href;
                  void copyText(absolute).then(
                    () => {
                      setManual(undefined);
                    },
                    () => {
                      setManualAttempt((attempt) => attempt + 1);
                      setManual({ link, value: absolute });
                    },
                  );
                }}
              >
                Copy link
              </MenuItem>
            </MenuContent>
          </Menu>
        )}
      </div>
      {manual && manual.link === link && (
        <ManualCopy
          key={manualAttempt}
          value={manual.value}
          label="Checkpoint link to copy by hand"
        />
      )}
      <h2 id={headingId} ref={heading} tabIndex={-1}>
        How it got here
      </h2>
      <ChapterStrip
        chapters={chapters}
        index={index}
        phone={view.phone}
        page={view.historyPage}
        onSelect={view.openHistory}
      />
      <CheckpointByline chapter={chapter} />
      {!chapter.records?.length && <Checkpoint chapter={chapter} />}
      {chapters.some(({ records }) => records?.length) && (
        <Snapshot view={view} chapters={chapters} chapter={chapter} />
      )}
      {shownVoided.map((entry) => (
        <PriorVerdict
          key={entry.id ?? `${String(entry.version)}:${entry.when}`}
          record={entry}
        />
      ))}
      {view.canAct && followUpPrompt && (
        <>
          <CopyButton
            className={css.followUp}
            variant="primary"
            size={view.buttonSize}
            text={followUpPrompt}
            label="Start a follow-up from here"
            copiedLabel="Copied prompt"
            failureAnnouncement=""
            onResult={(result) => {
              if (result === "failed")
                setManualFollowUpAttempt((attempt) => attempt + 1);
              setManualFollowUp(
                result === "failed" ? followUpPrompt : undefined,
              );
            }}
          />
          {manualFollowUp === followUpPrompt && (
            <ManualCopy
              key={manualFollowUpAttempt}
              label="Checkpoint follow-up prompt to copy by hand"
              value={manualFollowUp}
            />
          )}
        </>
      )}
    </section>
  );
}

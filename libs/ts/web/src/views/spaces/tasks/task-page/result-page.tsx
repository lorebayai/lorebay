"use client";

import { useTranslations } from "#translator";
import { Badge } from "@lorebay/ui/badge";
import { Button } from "@lorebay/ui/button";
import { TextEnd } from "@lorebay/ui/read-first";
import { CommentThread } from "@lorebay/ui/comment-thread";
import {
  ResultReader,
  type Doc,
  type ReadingMode,
} from "@lorebay/ui/result-reader";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import { ChoiceChip, ToggleChips } from "@lorebay/ui/toggle-chips";
import { Notice } from "@lorebay/ui/notice";
import type { ReactNode } from "react";
import { resultPartReadKey } from "../../requests/read-first-keys";
import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import { CommentsPanel } from "../../comments/comments-panel";
import { CompareView } from "./compare-view";
import { FileCard, FileWarning } from "./file-card";
import type { FileRecord } from "./files-model";
import { Mark } from "./frame";
import { Headline } from "./tabs";
import { TaskFilesTab } from "./task-files-tab";
import { renderTaskCheckpoint } from "./task-result-review";
import type { TaskView } from "./use-task";
import { DeliveredWork } from "./views";
import { showsReviewBar } from "./review-bar";
import { VersionSwitcher, resultChoices } from "./version-switcher";
import css from "./result-page.module.css";

interface ResultItem {
  id: string;
  title: string;
  asks: number;
  doc?: Doc;
  file?: FileRecord;
}

// Result ids are UUIDs or slugs; the colon keeps the summary tab from naming a file.
const SUMMARY = ":summary";

export function resultReadPartIds(view: TaskView): string[] {
  const delivered = view.scene.kind === "delivered";
  const body = delivered ? view.content.delivered : undefined;
  const hasBody = Boolean(
    body?.markdown || body?.document || body?.notices?.length,
  );
  const found = resultItems(view);
  if (hasBody && found.length > 0) return [SUMMARY, ...found.map((i) => i.id)];
  if (found.length > 0) return found.map((i) => i.id);
  if (hasBody) return [SUMMARY];
  return [""];
}

export function isResultSummaryPart(partId: string): boolean {
  return partId === SUMMARY;
}

function resultItems(view: TaskView): ResultItem[] {
  const requested = view.reading?.fileId;
  const asks = (id: string) =>
    view.reading?.places.filter(({ fileId }) => fileId === id).length ?? 0;
  const items = new Map<string, ResultItem>();
  for (const doc of view.documents)
    items.set(doc.id, {
      id: doc.id,
      title: doc.title,
      asks: asks(doc.id),
      doc,
    });
  for (const file of view.files) {
    if (file.group !== "review") continue;
    const item = items.get(file.id);
    if (item) item.file = file;
    else
      items.set(file.id, {
        id: file.id,
        title: file.title,
        asks: asks(file.id),
        file,
      });
  }
  return [...items.values()].sort(
    (a, b) => Number(b.id === requested) - Number(a.id === requested),
  );
}

function askCount(view: TaskView) {
  return view.reading?.places.length ?? 0;
}

/** Brings the next ask after the current scroll position into view; past the last, the first. */
export function AsksCount({ view }: { view: TaskView }) {
  const t = useTranslations();
  const count = askCount(view);
  if (!count) return null;
  return (
    <button
      type="button"
      className={css.asks}
      data-phone={view.phone || undefined}
      onClick={() => {
        const reduced =
          document.documentElement.dataset.motion === "reduce" ||
          window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        const blocks = Array.from(
          document.querySelectorAll<HTMLElement>("[data-block][data-ask]"),
        );
        const target = (block: HTMLElement) =>
          block.querySelector<HTMLElement>("[data-block-passage]") ?? block;
        const next =
          blocks.find(
            (block) => target(block).getBoundingClientRect().top > 40,
          ) ?? blocks[0];
        if (next) {
          const place = target(next);
          place.scrollIntoView({
            block: "start",
            behavior: reduced ? "instant" : "smooth",
          });
          place.focus({ preventScroll: true });
          return;
        }
        const first = view.reading?.places[0];
        if (first) view.revealInReader(first.fileId, first.blockId);
      }}
    >
      {t("web.tasks.taskPage.asksCount", { count })}
    </button>
  );
}

function ModeSwitch({
  mode,
  onChange,
}: {
  mode: ReadingMode;
  onChange: (mode: ReadingMode) => void;
}) {
  const t = useTranslations();
  return (
    <SegmentedControl
      aria-label={t("web.tasks.taskPage.readingMode")}
      value={mode}
      onValueChange={(value) => {
        if (value === "changes" || value === "whole") onChange(value);
      }}
    >
      <SegmentedControlItem value="changes">
        {t("web.tasks.taskPage.changesMode")}
      </SegmentedControlItem>
      <SegmentedControlItem value="whole">
        {t("web.tasks.taskPage.wholeFileMode")}
      </SegmentedControlItem>
    </SegmentedControl>
  );
}

function ModeLine({
  version,
  mode,
  onChange,
}: {
  version: number;
  mode: ReadingMode;
  onChange: (mode: ReadingMode) => void;
}) {
  const t = useTranslations();
  return (
    <p
      className={css.modeLine}
      role="group"
      aria-label={t("web.tasks.taskPage.readingMode")}
    >
      <button
        type="button"
        aria-pressed={mode === "changes"}
        onClick={() => {
          onChange("changes");
        }}
      >
        {t("web.tasks.taskPage.changesSinceVersion", { version: version - 1 })}
      </button>
      <span aria-hidden="true"> · </span>
      <button
        type="button"
        aria-pressed={mode === "whole"}
        onClick={() => {
          onChange("whole");
        }}
      >
        {t("web.tasks.taskPage.wholeFileMode")}
      </button>
    </p>
  );
}

function FilesRow({
  items,
  selected,
  phone,
  onSelect,
  children,
}: {
  items: readonly ResultItem[];
  selected: string;
  phone: boolean;
  onSelect: (id: string) => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  if (phone) {
    return (
      <ToggleChips
        variant="scroll"
        aria-label={t("web.tasks.taskPage.resultFiles")}
        className={css.fileChips}
      >
        {items.map((item) => (
          <ChoiceChip
            key={item.id}
            size="phone"
            className={css.chip}
            pressed={item.id === selected}
            count={item.asks > 0 ? item.asks : undefined}
            onPressedChange={(pressed) => {
              if (pressed) onSelect(item.id);
            }}
          >
            {item.title}
          </ChoiceChip>
        ))}
      </ToggleChips>
    );
  }
  return (
    <div className={css.filesRow}>
      <TabsList
        aria-label={t("web.tasks.taskPage.resultFiles")}
        className={css.fileTabs}
      >
        {items.map((item) => (
          <TabsTab key={item.id} value={item.id}>
            {item.title}
            {item.asks > 0 && (
              <Badge variant="total" size="sm">
                {item.asks}
              </Badge>
            )}
          </TabsTab>
        ))}
        <TabsIndicator />
      </TabsList>
      {children}
    </div>
  );
}

function FileThread({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!view.fileComments?.length) return null;
  return (
    <section
      className={css.thread}
      aria-label={t("web.tasks.taskPage.commentsOnFile")}
    >
      <h2>{t("web.tasks.taskPage.commentsOnFile")}</h2>
      <CommentThread
        variant="embedded"
        comments={view.fileComments.map(({ author, date, words }, index) => ({
          id: `file-comment-${String(index)}`,
          author: { id: author, name: author },
          age: date,
          text: words,
        }))}
      />
    </section>
  );
}

export function ResultPage({ view }: { view: TaskView }) {
  const t = useTranslations();
  const delivered = view.scene.kind === "delivered";
  const body = delivered ? view.content.delivered : undefined;
  const hasBody = Boolean(
    body?.markdown || body?.document || body?.notices?.length,
  );
  const found = resultItems(view);
  // A finished result's supporting files share one list with the added ones, under one heading.
  const attachments = view.files.filter(
    ({ id, group, addedBy }) =>
      addedBy !== undefined ||
      (delivered && group === "support" && !found.some((tab) => tab.id === id)),
  );
  const summaryTab = hasBody && found.length > 0;
  const items = summaryTab
    ? [
        { id: SUMMARY, title: t("web.tasks.taskPage.summaryTab"), asks: 0 },
        ...found,
      ]
    : found;
  const requested = view.reading?.fileId;
  if (view.historyRequest) return null;
  const fallback = hasBody
    ? SUMMARY
    : (found.find(({ id }) => id === requested) ?? found[0])?.id;
  const selected =
    [view.previewFile, view.resultFile].find(
      (id) => id && found.some((item) => item.id === id),
    ) ?? fallback;
  const item = found.find(({ id }) => id === selected);
  const comparable = Boolean(item?.doc && !item.doc.singleVersion);
  const mode: ReadingMode = comparable ? view.readingMode : "whole";
  const reading = comparable && view.version > 1;
  const onMode = (next: ReadingMode) => {
    view.setReadingMode(next);
  };
  const latest = view.latestVersion ?? view.version;
  const earlier = view.version < latest;
  const compareDoc =
    item?.doc ?? view.documents.find((doc) => !doc.singleVersion);
  const compareDocs = compareDoc
    ? view.documents.filter(({ id }) => id === compareDoc.id)
    : [];
  const choices = resultChoices(view, t);
  const hasSwitcher = choices.length > 1;
  const canCompare =
    Boolean(compareDoc && !compareDoc.singleVersion) &&
    latest > 1 &&
    hasSwitcher;
  const barShown = showsReviewBar(view);
  const select = (id: string) => {
    if (id === SUMMARY) view.closeFilePreview();
    else if (view.hasResultDocument(id)) view.revealInReader(id);
    else view.openFilePreview(id);
  };
  const warning = (id: string) => {
    const file = view.files.find(
      (candidate) => candidate.id === id && candidate.hiddenRun,
    );
    return file && <FileWarning file={file} />;
  };
  const content = item ? (
    item.doc ? (
      <ResultReader
        version={view.version}
        fileId={item.id}
        request={view.readingFileRequest}
        phone={view.phone}
        lineInBar={view.decisionAsk?.kind === "verdict"}
        modeControl={false}
        mode={mode}
        onModeChange={onMode}
        documents={view.documents}
        reading={view.reading}
        footer={delivered ? undefined : <Headline view={view} />}
        warning={warning}
        renderAuthor={(author) => <Mark name={author} />}
        onWhenAppeared={
          view.content.history?.length ? view.whenAppeared : undefined
        }
      />
    ) : item.file ? (
      <FileCard file={item.file} phone={view.phone} />
    ) : null
  ) : hasBody ? (
    <DeliveredWork view={view} content={body} />
  ) : null;
  const lead = view.phone
    ? reading && (
        <ModeLine version={view.version} mode={mode} onChange={onMode} />
      )
    : null;
  const controls =
    !view.phone && (reading || hasSwitcher || canCompare) ? (
      <span className={css.filesControls}>
        {reading && <ModeSwitch mode={mode} onChange={onMode} />}
        <VersionSwitcher view={view} />
        {canCompare && (
          <Button
            variant="ghost"
            size="md"
            onClick={() => {
              view.openCompare();
            }}
          >
            {t("web.tasks.taskPage.compareAction")}
          </Button>
        )}
      </span>
    ) : null;
  const row =
    items.length > 0 ? (
      <FilesRow
        items={items}
        selected={selected ?? ""}
        phone={view.phone}
        onSelect={select}
      >
        {controls}
      </FilesRow>
    ) : null;
  const bodyContent =
    view.compareOpen && compareDoc ? (
      <CompareView
        view={view}
        docs={compareDocs.length ? compareDocs : [compareDoc]}
        onDone={() => {
          view.closeCompare();
        }}
      />
    ) : view.phone || !row ? (
      <>
        {row}
        {!row && controls && <div className={css.controlsOnly}>{controls}</div>}
        {lead}
        {content}
      </>
    ) : (
      <Tabs
        value={selected ?? ""}
        onValueChange={(value) => {
          if (value) select(value);
        }}
      >
        {row}
        <TabsPanel value={selected ?? ""} className={css.panel}>
          {content}
        </TabsPanel>
      </Tabs>
    );
  return (
    <div className={css.result} data-phone={view.phone || undefined}>
      {earlier && (
        <div className={css.earlier}>
          <p>
            {t("web.tasks.taskPage.readingEarlierVersion", {
              version: view.version,
              latest,
            })}
          </p>
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "md"}
            onClick={view.latest}
          >
            {t("web.tasks.taskPage.backToVersion", { version: latest })}
          </Button>
        </div>
      )}
      {!view.compareOpen &&
        view.takenBackDecisions?.map(({ id, words }) => (
          <Notice key={id}>{words}</Notice>
        ))}
      {bodyContent}
      {!view.compareOpen &&
        (attachments.length > 0 || (!earlier && Boolean(view.adding))) && (
          <TaskFilesTab
            view={view}
            files={attachments}
            active
            adding={earlier ? undefined : view.adding}
            heading={
              attachments.length === 0
                ? t("web.tasks.taskPage.fileGroup", { group: "support" })
                : undefined
            }
            emptyBox={false}
          />
        )}
      {!view.compareOpen && item && item.id === view.reading?.fileId && (
        <FileThread view={view} />
      )}
      {!view.compareOpen && view.result && !barShown && (
        <ResultReview
          review={view.result}
          phone={view.phone}
          navigation={view.navigation}
          spaceId={view.spaceId}
          renderCheckpoint={renderTaskCheckpoint(view)}
        />
      )}
      {!view.compareOpen && view.canDecideResult && (
        <TextEnd
          textKey={resultPartReadKey(
            view.spaceId,
            view.scene.id,
            view.version,
            selected ?? "",
          )}
        />
      )}
      {!view.compareOpen && view.resultComments && (
        <CommentsPanel
          record={view.resultComments}
          layout="result"
          phone={view.phone}
          labelId={view.resultCommentsHeading}
        />
      )}
    </div>
  );
}

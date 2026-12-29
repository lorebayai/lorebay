"use client";

import { useTranslations } from "#translator";
import { Badge } from "@lorebay/ui/badge";
import { Button } from "@lorebay/ui/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { TextEnd, useReadFirstVersion } from "@lorebay/ui/read-first";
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
import { ChevronsDown, EyeOff } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { resultPartReadKey } from "../../requests/read-first-keys";
import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import { CommentsPanel } from "../../comments/comments-panel";
import { CompareView } from "./compare-view";
import { FileCard, FileWarning } from "./file-card";
import type { FileRecord } from "./files-model";
import { Mark, Pips } from "./frame";
import { isUnrequestedDelivery } from "./model";
import {
  canAcceptResultNow,
  hasUnavailableHiddenRuns,
  hiddenTextFilesCount,
  isResultSummaryPart,
  resultHasBody,
  resultReadPartIds,
  revealUnreadPart,
  unreadResultPart,
} from "./result-read";
import { Headline } from "./tabs";
import { renderTaskCheckpoint } from "./task-result-review";
import { TestedContent } from "./tested-popover";
import { checkedWords, type TaskView } from "./use-task";
import { DeliveredWork } from "./views";
import { showsReviewBar } from "./review-bar";
import css from "./result-page.module.css";

export { isResultSummaryPart, resultReadPartIds };

interface ResultItem {
  id: string;
  title: string;
  asks: number;
  doc?: Doc;
  file?: FileRecord;
}

const SUMMARY = ":summary";
const PRESS_GUARD_MS = 600;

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

/** Brings the next ask after the current scroll position into view; past the last, the first. */
export function AsksCount({
  view,
  onJump,
}: {
  view: TaskView;
  onJump?: () => void;
}) {
  const t = useTranslations();
  const nextIndex = useRef(0);
  const places = view.reading?.places ?? [];
  const count = places.length;
  if (!count) return null;
  return (
    <button
      type="button"
      className={css.asks}
      data-phone={view.phone || undefined}
      onClick={() => {
        onJump?.();
        const reduced =
          document.documentElement.dataset.motion === "reduce" ||
          window.matchMedia("(prefers-reduced-motion: reduce)").matches;
        const targetPlace = places[nextIndex.current % places.length];
        nextIndex.current = (nextIndex.current + 1) % places.length;
        if (!targetPlace) return;
        const activeFile =
          view.previewFile ?? view.resultFile ?? view.reading?.fileId;
        if (targetPlace.fileId !== activeFile) {
          view.revealInReader(targetPlace.fileId, targetPlace.blockId);
          return;
        }
        const reader =
          document.querySelector<HTMLElement>("[data-review-reader]") ??
          document;
        const block = reader.querySelector<HTMLElement>(
          `[data-block="${CSS.escape(targetPlace.blockId)}"]`,
        );
        if (block) {
          const place =
            block.querySelector<HTMLElement>("[data-block-passage]") ?? block;
          place.scrollIntoView({
            block: "start",
            behavior: reduced ? "instant" : "smooth",
          });
          place.focus({ preventScroll: true });
          return;
        }
        view.revealInReader(targetPlace.fileId, targetPlace.blockId);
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
  position,
  onSelect,
  children,
}: {
  items: readonly ResultItem[];
  selected: string;
  phone: boolean;
  position?: string;
  onSelect: (id: string) => void;
  children?: ReactNode;
}) {
  const t = useTranslations();
  if (phone) {
    return (
      <div className={css.phoneFileBar}>
        {position && <span className={css.phoneFilePosition}>{position}</span>}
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
        {children}
      </div>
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

function ResultDecisionBar({
  view,
  showActions = true,
  onExpandPhone,
}: {
  view: TaskView;
  showActions?: boolean;
  onExpandPhone: () => void;
}) {
  const t = useTranslations();
  useReadFirstVersion();
  const failedIds = view.tested
    .filter(({ state }) => state === "failed")
    .map(({ id }) => id);
  const failedKey = `${String(view.version)}:${failedIds.join(",")}`;
  const [checksOpen, setChecksOpen] = useState(failedIds.length > 0);
  const seenFailed = useRef({ version: view.version, ids: new Set(failedIds) });
  useEffect(() => {
    const previous = seenFailed.current;
    const versionChanged = previous.version !== view.version;
    const hasNewFailure = failedIds.some(
      (id) => versionChanged || !previous.ids.has(id),
    );
    seenFailed.current = { version: view.version, ids: new Set(failedIds) };
    if (hasNewFailure) setChecksOpen(true);
  }, [failedKey, failedIds, view.version]);
  const shownAt = useRef(0);
  const hadUnread = useRef(false);
  const unread = unreadResultPart(view, view.version);
  const isUnread = Boolean(unread);
  const unavailableHidden = hasUnavailableHiddenRuns(view);
  const failedDocs = view.failedDocuments;
  const hiddenCount = hiddenTextFilesCount(view);
  const canAcceptNow = canAcceptResultNow(view, view.version);
  const canShowMain =
    view.canAccept &&
    !view.readOnly &&
    !view.reviewReadOnly &&
    !view.stale &&
    !view.compareOpen &&
    view.version === view.latestVersion &&
    failedDocs.length === 0;

  useLayoutEffect(() => {
    if (isUnread) {
      hadUnread.current = true;
      shownAt.current = performance.now();
    } else if (hadUnread.current) {
      shownAt.current = performance.now();
    }
  }, [isUnread]);

  const conflict =
    view.verdictConflict?.kind === "already_decided" ||
    view.verdictConflict?.kind === "version_changed"
      ? view.verdictConflict.message
      : view.decisionError;

  const checksSummary = view.tested.length
    ? (view.verifiedCount ?? checkedWords(view.tested, t))
    : t("web.tasks.taskReview.noChecksAgreed");

  return (
    <div className={css.pinnedFooter} data-result-decision-bar="">
      {conflict && (
        <OutcomeLine outcome={{ kind: "refused", message: conflict }} />
      )}
      {hiddenCount > 0 && (
        <p className={css.hiddenWarning}>
          <Icon icon={EyeOff} />
          <span>
            {t("web.tasks.taskReview.hiddenTextSentence", {
              count: hiddenCount,
            })}
          </span>
        </p>
      )}
      {unavailableHidden && (
        <p className={css.checksPlain}>
          {t("web.tasks.taskPage.hiddenTextScanUnavailable")}
        </p>
      )}
      {view.tested.length > 0 ? (
        <Disclosure open={checksOpen} onOpenChange={setChecksOpen}>
          <DisclosureTrigger variant="row" className={css.checksTrigger}>
            <span className={css.checksInline}>
              <Pips items={view.tested} />
              <span>{checksSummary}</span>
            </span>
          </DisclosureTrigger>
          <DisclosurePanel>
            <TestedContent
              view={view}
              onOpenEvidence={(file) => {
                view.openResultFile(file);
              }}
            />
          </DisclosurePanel>
        </Disclosure>
      ) : (
        <p className={css.checksPlain}>{checksSummary}</p>
      )}
      {showActions && !view.canAccept && view.acceptanceAuthority && (
        <p className={css.authorityNote}>{view.acceptanceAuthority}</p>
      )}
      {showActions && (view.canRequestChanges || canShowMain) && (
        <div className={css.decisionRow} data-phone={view.phone || undefined}>
          {view.canRequestChanges && (
            <Button
              type="button"
              variant="secondary"
              size={view.phone ? "touch" : "lg"}
              disabled={view.pendingVerdict}
              onClick={() => {
                view.openReview("changes");
              }}
            >
              {t("web.tasks.taskReview.requestChanges")}
            </Button>
          )}
          {canShowMain && (
            <Button
              type="button"
              variant="primary"
              size={view.phone ? "touch" : "lg"}
              data-main-action=""
              focusableWhenDisabled
              loading={view.pendingVerdict}
              disabled={view.pendingVerdict || (!isUnread && !canAcceptNow)}
              leadingIcon={isUnread ? ChevronsDown : undefined}
              onKeyDown={(event) => {
                if (
                  event.repeat &&
                  (event.key === "Enter" || event.key === " ")
                )
                  event.preventDefault();
              }}
              onClick={(event) => {
                if (unread) {
                  revealUnreadPart(view, unread, view.version, onExpandPhone);
                  return;
                }
                if (
                  event.detail > 0 &&
                  hadUnread.current &&
                  performance.now() - shownAt.current < PRESS_GUARD_MS
                ) {
                  return;
                }
                if (canAcceptNow) {
                  view.decide(
                    "accepted",
                    undefined,
                    event.detail > 0,
                    undefined,
                    true,
                  );
                }
              }}
            >
              {isUnread
                ? t("web.tasks.taskReview.readTheRest")
                : t("web.tasks.looksGood")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

export function ResultPage({ view }: { view: TaskView }) {
  const t = useTranslations();
  const [phoneExpanded, setPhoneExpanded] = useState(false);
  const [initialToken] = useState(() => view.readingFileRequest?.token ?? 0);
  const [previewOverflow, setPreviewOverflow] = useState(false);
  const previewRef = useRef<HTMLDivElement>(null);
  const delivered = view.scene.kind === "delivered";
  const body = delivered ? view.content.delivered : undefined;
  const hasBody = resultHasBody(view);
  const found = resultItems(view);
  const failedDocs = view.failedDocuments;
  const selectedFailed = failedDocs.some(
    ({ id }) => id === (view.previewFile ?? view.resultFile),
  );
  const unrequested =
    isUnrequestedDelivery(view.scene) &&
    !view.verdict &&
    !view.reviewer &&
    (view.canAccept || view.canRequestChanges);
  const waitingReview =
    view.canDecideResult &&
    !view.compareOpen &&
    (view.decisionAsk?.kind === "verdict" || unrequested);
  const revealedByRequest =
    (view.readingFileRequest?.token ?? 0) > initialToken;
  const clipPhone =
    view.phone && waitingReview && !phoneExpanded && !revealedByRequest;
  useLayoutEffect(() => {
    const box = previewRef.current;
    if (!clipPhone || !box) {
      setPreviewOverflow(false);
      return;
    }
    const measure = () => {
      setPreviewOverflow(box.scrollHeight > box.clientHeight + 1);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    return () => {
      observer.disconnect();
    };
  }, [clipPhone, view.version, view.resultFile, view.previewFile]);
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
  const barShown = showsReviewBar(view);
  const select = (id: string) => {
    if (id === SUMMARY) view.showSummary();
    else if (view.hasResultDocument(id)) view.revealInReader(id);
    else view.openFilePreview(id);
  };
  const warning = (id: string) => {
    const file = view.files.find(
      (candidate) =>
        candidate.id === id &&
        (candidate.hiddenRun ||
          (candidate.hiddenRuns !== undefined && candidate.hiddenRuns > 0)),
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
    !view.phone && reading ? (
      <span className={css.filesControls}>
        <ModeSwitch mode={mode} onChange={onMode} />
      </span>
    ) : null;
  const selectedIndex = items.findIndex(({ id }) => id === selected);
  const phonePosition =
    view.phone && items.length > 1 && selectedIndex >= 0
      ? t("web.tasks.taskPage.filePosition", {
          current: selectedIndex + 1,
          total: items.length,
        })
      : undefined;
  const row =
    items.length > 0 ? (
      <FilesRow
        items={items}
        selected={selected ?? ""}
        phone={view.phone}
        position={phonePosition}
        onSelect={select}
      >
        <AsksCount
          view={view}
          onJump={() => {
            setPhoneExpanded(true);
          }}
        />
        {controls}
      </FilesRow>
    ) : null;
  const textEnd =
    !view.compareOpen &&
    view.canDecideResult &&
    !selectedFailed &&
    failedDocs.length === 0 ? (
      <TextEnd
        clipped={clipPhone && previewOverflow}
        textKey={resultPartReadKey(
          view.spaceId,
          view.scene.id,
          view.version,
          selected ?? "",
        )}
      />
    ) : null;
  const wrappedContent = clipPhone ? (
    <>
      <div
        ref={previewRef}
        className={css.previewClip}
        data-phone-preview-clip=""
        data-overflowing={previewOverflow || undefined}
      >
        {content}
        {textEnd}
      </div>
      {previewOverflow && (
        <Button
          type="button"
          variant="ghost"
          size="touch"
          className={css.expandPreview}
          onClick={() => {
            setPhoneExpanded(true);
          }}
        >
          {t("web.tasks.taskReview.readTheRest")}
        </Button>
      )}
    </>
  ) : (
    content
  );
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
        {wrappedContent}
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
      {failedDocs.length > 0 && (
        <OutcomeLine
          outcome={{
            kind: "failed",
            message: t("web.tasks.taskPage.readFilesFailed"),
          }}
          onRetry={view.onRetry}
        />
      )}
      {bodyContent}
      {!view.compareOpen &&
        view.result &&
        (barShown || waitingReview) &&
        view.result.task.result.open.length > 0 && (
          <ResultReview
            review={{
              ...view.result,
              task: {
                ...view.result.task,
                result: {
                  ...view.result.task.result,
                  decisions: [],
                  verified: [],
                  next: "",
                },
              },
            }}
            phone={view.phone}
            navigation={view.navigation}
            spaceId={view.spaceId}
            renderCheckpoint={renderTaskCheckpoint(view)}
          />
        )}
      {!clipPhone && textEnd}
      <ResultDecisionBar
        view={view}
        showActions={waitingReview}
        onExpandPhone={() => {
          setPhoneExpanded(true);
        }}
      />
      {!view.compareOpen && item && item.id === view.reading?.fileId && (
        <FileThread view={view} />
      )}
      {!view.compareOpen && view.result && !barShown && !waitingReview && (
        <ResultReview
          review={view.result}
          phone={view.phone}
          navigation={view.navigation}
          spaceId={view.spaceId}
          renderCheckpoint={renderTaskCheckpoint(view)}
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

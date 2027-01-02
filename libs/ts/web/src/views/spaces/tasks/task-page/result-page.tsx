"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { PromptCopyAction } from "../../prompt-copy-action";
import { PhoneAskHeader, PhoneTaskScreen } from "./phone-task-screen";
import { Icon } from "@lorebay/ui/icon";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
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
import { Notice } from "@lorebay/ui/notice";
import { PhoneSheet, PhoneSheetContent } from "@lorebay/ui/phone-sheet";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Check, ChevronsDown, EyeOff } from "lucide-react";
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
import { ChecksFold } from "./checks-fold";
import { CompareView } from "./compare-view";
import { FileCard, FileWarning } from "./file-card";
import type { FileRecord } from "./files-model";
import { Mark } from "./frame";
import { isUnrequestedDelivery } from "./model";
import {
  canAcceptResultNow,
  hasUnavailableHiddenRuns,
  hiddenTextFilesCount,
  isResultSummaryPart,
  resultHasBody,
  resultItemIds,
  resultReadPartIds,
  revealUnreadPart,
  unreadResultPart,
} from "./result-read";
import { CheckReviewView } from "./check-review-view";
import { orderReviewChecks } from "./check-evidence";
import { ResultReviewSheet } from "./result-review-sheet";
import { Headline } from "./tabs";
import { renderTaskCheckpoint } from "./task-result-review";
import { SeeDetailsLine } from "./task-sheet";

export function isWaitingResultReview(view: TaskView) {
  const unrequested =
    isUnrequestedDelivery(view.scene) &&
    !view.verdict &&
    !view.reviewer &&
    (view.canAccept || view.canRequestChanges);
  return (
    view.layout !== "sheet" &&
    view.canDecideResult &&
    !view.compareOpen &&
    (view.decisionAsk?.kind === "verdict" || unrequested)
  );
}

export function isWordsResultReview(view: TaskView) {
  const acceptedResult =
    (view.scene.kind === "result" || view.scene.kind === "delivered") &&
    (view.verdict === "accepted" ||
      (view.decidedNow && view.scene.status === "accepted"));
  return (
    view.layout === "page" &&
    !view.compareOpen &&
    !view.historyRequest &&
    resultItemIds(view).length === 0 &&
    (isWaitingResultReview(view) || acceptedResult)
  );
}
import { TestedContent } from "./tested-popover";
import { checkedWords, type TaskView } from "./use-task";
import { DeliveredWork } from "./views";
import { showsReviewBar } from "./review-bar";
import css from "./result-page.module.css";

export function ReturnedAgentGuidance({
  view,
  showAction = true,
}: {
  view: TaskView;
  showAction?: boolean;
}) {
  const t = useTranslations();
  const { scene } = view;
  if (!scene.agentGone || scene.status !== "returned" || view.historyRequest)
    return null;
  return (
    <div className={css.returnedGuidance} data-phone={view.phone || undefined}>
      <h2>{t("web.tasks.display.groupNeedsALook")}</h2>
      <p>{t("web.tasks.reviewSheet.agentGone", { agent: scene.agent })}</p>
      {showAction && view.canAct && scene.nextAttemptPrompt && (
        <PromptCopyAction
          variant="secondary"
          size={view.buttonSize}
          text={scene.nextAttemptPrompt}
          label={t("web.tasks.taskReview.copyPromptShort")}
          fallbackLabel={t("web.tasks.taskPage.nextAttemptPromptCopyFallback")}
        />
      )}
    </div>
  );
}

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

export function resultHasSummaryTab(view: TaskView) {
  return resultHasBody(view) && resultItems(view).length > 0;
}

/** Centered phone screen for a returned result, keeping the requested change and prompt upfront. */
export function ReturnedPhoneView({
  view,
  onOpenResult,
}: {
  view: TaskView;
  onOpenResult: () => void;
}) {
  const t = useTranslations();
  const { scene } = view;
  const promptText =
    (view.canAct ? scene.nextAttemptPrompt : undefined) ??
    (view.decisionAsk?.kind === "prompt"
      ? view.decisionAsk.prompt?.text
      : undefined);
  const reason = view.verdictReason || scene.why;
  const ageText = scene.settledAge
    ? t("web.tasks.taskPage.returnedAgo", { age: scene.settledAge })
    : scene.word;
  const meta = [ageText, scene.verdictTag].filter(Boolean).join(" · ");
  return (
    <PhoneTaskScreen
      center={
        <>
          <Mark
            name={scene.statusBy ?? scene.agent}
            harness={scene.harness}
            size="xl"
          />
          <h2 className={css.returnedPhoneHeading}>
            {reason ? <q dir="auto">{reason}</q> : scene.word}
          </h2>
          {meta !== (reason || scene.word) && (
            <p className={css.returnedPhoneMeta}>{meta}</p>
          )}
          <ReturnedAgentGuidance view={view} showAction={false} />
        </>
      }
      foot={
        <>
          {promptText && (
            <PromptCopyAction
              variant="primary"
              size="touch"
              text={promptText}
              label={t("web.tasks.taskReview.copyPromptShort")}
              fallbackLabel={t(
                "web.tasks.taskPage.nextAttemptPromptCopyFallback",
              )}
            />
          )}
          <Button variant="secondary" size="touch" onClick={onOpenResult}>
            {t("web.tasks.taskPage.openResult")}
          </Button>
          <SeeDetailsLine view={view} />
        </>
      }
    />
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
        const targetPlace = places[nextIndex.current % places.length];
        nextIndex.current = (nextIndex.current + 1) % places.length;
        if (!targetPlace) return;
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

function useResultChecksOpen(view: TaskView) {
  const failedIds = view.tested
    .filter(({ state }) => state === "failed")
    .map(({ id }) => id);
  const failedKey = `${String(view.version)}:${failedIds.join(",")}`;
  const [checksOpen, setChecksOpen] = useState(
    failedIds.length > 0 ||
      Boolean(view.initialTested || view.initialCheck || view.initialTestedRow),
  );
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
  return [checksOpen, setChecksOpen] as const;
}

const observeChecksScroll = (node: HTMLDivElement | null) =>
  node ? observeBlockScrollEdges(node) : undefined;

function ResultChecks({
  view,
  open,
  onOpenChange,
}: {
  view: TaskView;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const t = useTranslations();
  const unavailableHidden = hasUnavailableHiddenRuns(view);
  const hiddenCount = hiddenTextFilesCount(view);
  const states = view.tested.map((item) =>
    item.state === "claimed" ? ("says" as const) : item.state,
  );
  const checksSummary = view.tested.length
    ? (view.verifiedCount ?? checkedWords(view.tested, t))
    : t("web.tasks.taskReview.noChecksAgreed");
  const lead = (
    <>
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
    </>
  );
  return (
    <ChecksFold
      className={css.checksSlot}
      triggerVariant={
        view.phone && isWaitingResultReview(view) ? "detail" : "row"
      }
      triggerClassName={css.checksTrigger}
      states={states}
      summary={checksSummary}
      emptyLabel={t("web.tasks.taskReview.noChecksAgreed")}
      open={open}
      onOpenChange={onOpenChange}
      lead={hiddenCount > 0 || unavailableHidden ? lead : undefined}
    >
      <div ref={observeChecksScroll} className={css.checksScroll}>
        <TestedContent
          view={view}
          onOpenEvidence={(file) => {
            view.openResultFile(file);
          }}
        />
      </div>
    </ChecksFold>
  );
}

function ResultDecisionBar({
  view,
  showActions = true,
  clipOverflow = false,
  onExpandPhone,
}: {
  view: TaskView;
  showActions?: boolean;
  clipOverflow?: boolean;
  onExpandPhone: () => void;
}) {
  const t = useTranslations();
  useReadFirstVersion();
  const shownAt = useRef(0);
  const hadUnread = useRef(false);
  const unread = unreadResultPart(view, view.version);
  const isUnread = Boolean(unread);
  const showReadRest = isUnread || clipOverflow;
  const failedDocs = view.failedDocuments;
  const canAcceptNow = canAcceptResultNow(view, view.version);
  const canShowMain =
    view.canAccept &&
    !view.readOnly &&
    !view.reviewReadOnly &&
    !view.stale &&
    !view.compareOpen &&
    view.version === view.latestVersion &&
    failedDocs.length === 0;
  const showPrimary = canShowMain || clipOverflow;

  useLayoutEffect(() => {
    if (showReadRest) {
      hadUnread.current = true;
      shownAt.current = performance.now();
    } else if (hadUnread.current) {
      shownAt.current = performance.now();
    }
  }, [showReadRest]);

  const conflict =
    view.verdictConflict?.kind === "already_decided" ||
    view.verdictConflict?.kind === "version_changed"
      ? view.verdictConflict.message
      : view.decisionError;

  return (
    <div className={css.pinnedFooter} data-result-decision-bar="">
      {!view.reviewOpen && !view.verdictDialog && (
        <OutcomeLine
          outcome={
            view.verdictStatus ??
            (conflict ? { kind: "refused", message: conflict } : undefined)
          }
        />
      )}
      {showActions && !view.canAccept && view.acceptanceAuthority && (
        <p className={css.authorityNote}>{view.acceptanceAuthority}</p>
      )}
      {showActions && view.canRequestChanges && view.scene.agentGone && (
        <p className={css.authorityNote}>
          {t("web.tasks.reviewSheet.agentGone", { agent: view.scene.agent })}
        </p>
      )}
      {showActions && (view.canRequestChanges || showPrimary) && (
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
          {showPrimary && (
            <Button
              type="button"
              variant="primary"
              size={view.phone ? "touch" : "lg"}
              data-main-action=""
              focusableWhenDisabled
              loading={view.pendingVerdict && !view.verdictStatus}
              disabled={view.pendingVerdict || (!showReadRest && !canAcceptNow)}
              leadingIcon={showReadRest ? ChevronsDown : undefined}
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
                if (clipOverflow) {
                  onExpandPhone();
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
              {showReadRest
                ? t("web.tasks.taskReview.readTheRest")
                : t("web.tasks.looksGood")}
            </Button>
          )}
        </div>
      )}
      {view.phone && showActions && (
        <div className={css.decisionDetails}>
          <SeeDetailsLine view={view} />
        </div>
      )}
    </div>
  );
}

function WordsResultReview({
  view,
  onCheckOpenChange,
}: {
  view: TaskView;
  onCheckOpenChange?: (open: boolean) => void;
}) {
  const scopeKey = `${view.taskId}:${String(view.version)}`;
  const [orderState, setOrderState] = useState<{
    key: string;
    ids: string[];
  }>(() => ({
    key: scopeKey,
    ids: orderReviewChecks(view.tested).map((item) => item.id),
  }));
  const [openCheckId, setOpenCheckId] = useState<string | undefined>(() =>
    view.initialCheck &&
    view.tested.some((item) => item.id === view.initialCheck)
      ? view.initialCheck
      : undefined,
  );
  const [restoreFocusId, setRestoreFocusId] = useState<string | undefined>();
  const [animateSwap, setAnimateSwap] = useState(false);
  const [passedOpen, setPassedOpen] = useState(false);
  const [commentsOpen, setCommentsOpen] = useState(() =>
    Boolean(view.resultComments?.linkedCommentId),
  );
  const [seenJump, setSeenJump] = useState(view.commentJump);
  const [seenLinked, setSeenLinked] = useState(
    view.resultComments?.linkedCommentId,
  );
  if (view.commentJump !== seenJump) {
    setSeenJump(view.commentJump);
    if (view.resultComments) setCommentsOpen(true);
  }
  if (view.resultComments?.linkedCommentId !== seenLinked) {
    setSeenLinked(view.resultComments?.linkedCommentId);
    if (view.resultComments?.linkedCommentId) setCommentsOpen(true);
  }
  const [announcement, setAnnouncement] = useState<{
    text: string;
    count: number;
  }>({ text: "", count: 0 });
  const activeIds =
    orderState.key === scopeKey
      ? orderState.ids
      : orderReviewChecks(view.tested).map((item) => item.id);
  if (orderState.key !== scopeKey) {
    setOrderState({
      key: scopeKey,
      ids: activeIds,
    });
  }
  const byId = new Map(view.tested.map((item) => [item.id, item]));
  const seen = new Set<string>();
  const ordered = [];
  for (const id of activeIds) {
    const entry = byId.get(id);
    if (entry) {
      ordered.push(entry);
      seen.add(id);
    }
  }
  for (const entry of view.tested) {
    if (!seen.has(entry.id)) ordered.push(entry);
  }
  const isCheckOpen = Boolean(
    openCheckId && ordered.some((item) => item.id === openCheckId),
  );

  useEffect(() => {
    onCheckOpenChange?.(isCheckOpen);
  }, [isCheckOpen, onCheckOpenChange]);

  useEffect(
    () => () => {
      onCheckOpenChange?.(false);
    },
    [onCheckOpenChange],
  );

  return (
    <>
      {isCheckOpen && openCheckId ? (
        <CheckReviewView
          key={`${view.taskId}:${String(view.version)}:${openCheckId}`}
          view={view}
          ordered={ordered}
          checkId={openCheckId}
          animate={animateSwap}
          onBack={() => {
            setAnimateSwap(false);
            setRestoreFocusId(openCheckId);
            setOpenCheckId(undefined);
          }}
          onSelectCheck={(nextId, viaKeyboard) => {
            setAnimateSwap(!viaKeyboard);
            setOpenCheckId(nextId);
          }}
          onSaved={(nextId, text, viaKeyboard) => {
            setAnnouncement((current) => ({
              text,
              count: current.count + 1,
            }));
            setAnimateSwap(!viaKeyboard);
            if (nextId) {
              setOpenCheckId(nextId);
            } else {
              setRestoreFocusId(openCheckId);
              setOpenCheckId(undefined);
            }
          }}
        />
      ) : (
        <>
          {view.takenBackDecisions?.map(({ id, words }) => (
            <Notice key={id}>{words}</Notice>
          ))}
          <ResultReviewSheet
            view={view}
            ordered={ordered}
            animate={animateSwap}
            onOpenCheck={(checkId, viaKeyboard) => {
              setAnimateSwap(!viaKeyboard);
              setOpenCheckId(checkId);
            }}
            restoreFocusId={restoreFocusId}
            onFocusRestored={() => {
              setRestoreFocusId(undefined);
            }}
            passedOpen={passedOpen}
            onPassedOpenChange={setPassedOpen}
          />
        </>
      )}
      {view.resultComments && (
        <CommentsPanel
          record={view.resultComments}
          layout="result"
          overlay
          phone={view.phone}
          open={commentsOpen}
          onClose={() => {
            setCommentsOpen(false);
          }}
          finalFocus={() =>
            !view.phone
              ? document.querySelector<HTMLElement>(
                  "[data-words-comments-button]",
                )
              : document.querySelector<HTMLElement>("[data-task-menu]")
          }
        />
      )}
      <VisuallyHidden role="status">
        <span key={announcement.count}>{announcement.text}</span>
      </VisuallyHidden>
    </>
  );
}

export function ResultPage(props: {
  view: TaskView;
  wide?: boolean;
  strip?: ReactNode;
  folds?: ReactNode;
  onCheckOpenChange?: (open: boolean) => void;
}) {
  if (isWordsResultReview(props.view)) {
    return (
      <WordsResultReview
        view={props.view}
        onCheckOpenChange={props.onCheckOpenChange}
      />
    );
  }
  return <ResultPageInner {...props} />;
}

function ResultPageInner({
  view,
  wide = false,
  strip,
  folds,
}: {
  view: TaskView;
  wide?: boolean;
  strip?: ReactNode;
  folds?: ReactNode;
}) {
  const t = useTranslations();
  const [checksOpen, setChecksOpen] = useResultChecksOpen(view);
  const [phoneExpanded, setPhoneExpanded] = useState(false);
  const [filePickerOpen, setFilePickerOpen] = useState(false);
  const [initialToken] = useState(() => view.readingFileRequest?.token ?? 0);
  const [initialCommentJump] = useState(() => view.commentJump);
  const [previewOverflow, setPreviewOverflow] = useState(false);
  const headlineRef = useRef<HTMLHeadingElement>(null);
  const [headlineCut, setHeadlineCut] = useState(false);
  const previewRef = useRef<HTMLDivElement>(null);
  const delivered = view.scene.kind === "delivered";
  const body = delivered ? view.content.delivered : undefined;
  const hasBody = resultHasBody(view);
  const found = resultItems(view);
  const failedDocs = view.failedDocuments;
  const selectedFailed = failedDocs.some(
    ({ id }) => id === (view.previewFile ?? view.resultFile),
  );
  const waitingReview = isWaitingResultReview(view);
  const revealedByRequest =
    Boolean(view.resultComments?.linkedCommentId) ||
    (view.readingFileRequest?.token ?? 0) > initialToken ||
    view.commentJump > initialCommentJump;
  const clipPhone =
    view.phone && waitingReview && !phoneExpanded && !revealedByRequest;
  const headlineText = view.scene.headline || view.scene.title;
  useLayoutEffect(() => {
    const box = previewRef.current;
    if (!clipPhone || !box) {
      setPreviewOverflow(false);
      setHeadlineCut(false);
      return;
    }
    const measure = () => {
      setPreviewOverflow(box.scrollHeight > box.clientHeight + 1);
      const headline = headlineRef.current;
      setHeadlineCut(
        headline !== null && headline.scrollHeight > headline.clientHeight + 1,
      );
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(box);
    if (headlineRef.current) observer.observe(headlineRef.current);
    return () => {
      observer.disconnect();
    };
  }, [
    clipPhone,
    headlineText,
    view.version,
    view.resultFile,
    view.previewFile,
  ]);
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
        hideStartButton={clipPhone}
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
  const selectedItem = items.find(({ id }) => id === selected);
  const phoneReviewCard = view.phone && waitingReview && !view.compareOpen;
  const phoneReviewIntro = phoneReviewCard && (
    <div className={css.phoneReviewBody}>
      <PhoneAskHeader
        name={view.scene.agent}
        harness={view.scene.harness}
        title={t(
          view.decisionAsk?.kind === "verdict"
            ? "web.tasks.taskPage.phoneAsksForReview"
            : "web.tasks.taskPage.phoneDelivered",
          { who: view.scene.agent },
        )}
        subtitle={view.scene.spaceName ?? view.scene.space}
      />
      <h2 ref={headlineRef} className={css.phoneReviewHeadline}>
        {headlineText}
      </h2>
    </div>
  );
  const phoneFileHeader =
    items.length > 0 &&
    selectedItem &&
    (items.length > 1 && phonePosition ? (
      <button
        type="button"
        className={css.phoneFileButton}
        aria-haspopup="dialog"
        onClick={() => {
          setFilePickerOpen(true);
        }}
      >
        <span className={css.phoneFileName}>{selectedItem.title}</span>{" "}
        <span className={css.phoneFilePosition}>{phonePosition}</span>
      </button>
    ) : (
      <div className={css.phoneFileBar}>
        <span className={css.phoneFileName}>{selectedItem.title}</span>
        {phonePosition && (
          <span className={css.phoneFilePosition}>{phonePosition}</span>
        )}
      </div>
    ));
  const wrappedContent = phoneReviewCard ? (
    <div className={css.phoneReviewPreview}>
      {phoneFileHeader}
      <div
        ref={clipPhone ? previewRef : undefined}
        className={clipPhone ? css.previewClip : css.phoneResultCard}
        data-phone-preview-clip={clipPhone ? "" : undefined}
        data-phone-result-card={!clipPhone ? "" : undefined}
        data-overflowing={(clipPhone && previewOverflow) || undefined}
      >
        {content}
        {clipPhone ? textEnd : null}
      </div>
      {!clipPhone && lead && <div className={css.phoneModeRow}>{lead}</div>}
    </div>
  ) : !view.phone && !view.compareOpen && content ? (
    <div className={css.paperSheet}>{content}</div>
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
    ) : phoneReviewCard ? (
      <>
        {phoneReviewIntro}
        {wrappedContent}
      </>
    ) : view.phone || !row ? (
      <>
        {phoneReviewIntro}
        {view.phone && items.length > 1 ? (
          <>
            <div className={css.fileChipRow}>{row}</div>
            <div className={css.fileChoiceRow}>{phoneFileHeader}</div>
          </>
        ) : (
          row
        )}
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
          {wrappedContent}
        </TabsPanel>
      </Tabs>
    );
  const checksNode = (
    <ResultChecks view={view} open={checksOpen} onOpenChange={setChecksOpen} />
  );
  const selectedDoc = item?.doc;
  const openingPlace =
    selectedDoc && selectedDoc.id === view.readingFileRequest?.id
      ? view.readingFileRequest.place
      : undefined;
  const docShowsChanges = Boolean(
    selectedDoc &&
    view.version > 1 &&
    mode === "changes" &&
    !selectedDoc.singleVersion,
  );
  const clipHasOmittedPrefix = Boolean(
    selectedDoc && !docShowsChanges && openingPlace,
  );
  const clipHasMore =
    previewOverflow ||
    headlineCut ||
    items.length > 1 ||
    reading ||
    clipHasOmittedPrefix ||
    Boolean(view.fileComments?.length);
  const decisionBarNode = view.layout !== "sheet" && (
    <ResultDecisionBar
      view={view}
      showActions={waitingReview}
      clipOverflow={clipPhone && clipHasMore}
      onExpandPhone={() => {
        setPhoneExpanded(true);
      }}
    />
  );
  const noticesAndContent = (
    <>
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
      {!view.compareOpen &&
        view.takenBackDecisions?.map(({ id, words }) => (
          <Notice key={id}>{words}</Notice>
        ))}
      {bodyContent}
      {!clipPhone && textEnd}
    </>
  );
  const afterBar = (
    <>
      {!view.compareOpen && item && item.id === view.reading?.fileId && (
        <FileThread view={view} />
      )}
      {view.layout !== "sheet" &&
        !view.compareOpen &&
        view.result &&
        !barShown &&
        !waitingReview && (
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
    </>
  );
  const useWideLayout = wide && !view.phone && !view.compareOpen;
  const stickyDesktopFoot = !view.phone && waitingReview && !view.compareOpen;
  const stickyPhoneFoot = view.phone && waitingReview && !view.compareOpen;
  const desktopReading = stickyDesktopFoot ? (
    <div className={css.readingArea}>
      {noticesAndContent}
      <div className={css.desktopFoot}>
        {checksNode}
        {decisionBarNode}
      </div>
    </div>
  ) : stickyPhoneFoot ? (
    <>
      {noticesAndContent}
      <div className={css.phoneFoot}>
        {checksNode}
        {decisionBarNode}
      </div>
    </>
  ) : (
    <>
      {noticesAndContent}
      {checksNode}
      {decisionBarNode}
    </>
  );
  return (
    <div
      className={css.result}
      data-result-root=""
      data-wide-result={useWideLayout || undefined}
      data-phone={view.phone || undefined}
      data-phone-review={(view.phone && waitingReview) || undefined}
      data-expanded={(view.phone && waitingReview && !clipPhone) || undefined}
      data-checks-open={(view.tested.length > 0 && checksOpen) || undefined}
    >
      {useWideLayout ? (
        <div className={css.wideResultGrid}>
          <div className={css.wideResultMain}>
            {strip}
            {desktopReading}
            {afterBar}
          </div>
          <aside className={css.wideResultSide}>{folds}</aside>
        </div>
      ) : (
        <>
          {desktopReading}
          {!clipPhone && afterBar}
        </>
      )}
      {view.phone && items.length > 1 && (
        <PhoneSheet open={filePickerOpen} onOpenChange={setFilePickerOpen}>
          <PhoneSheetContent
            variant="question"
            size="resting"
            title={t("web.tasks.taskPage.resultFiles")}
          >
            <ul className={css.filePickerList}>
              {items.map((candidate, index) => {
                const isSelected = candidate.id === selected;
                return (
                  <li key={candidate.id}>
                    <button
                      type="button"
                      className={css.filePickerRow}
                      aria-current={isSelected || undefined}
                      onClick={() => {
                        setPhoneExpanded(true);
                        select(candidate.id);
                        setFilePickerOpen(false);
                      }}
                    >
                      <span>{candidate.title}</span>
                      <span className={css.filePickerMeta}>
                        <span>
                          {t("web.tasks.taskPage.filePosition", {
                            current: index + 1,
                            total: items.length,
                          })}
                        </span>
                        {isSelected && <Icon icon={Check} />}
                      </span>
                    </button>
                  </li>
                );
              })}
            </ul>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
    </div>
  );
}

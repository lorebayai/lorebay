import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { useState, type ReactNode } from "react";
import { CommentsPanel } from "../../comments/comments-panel";
import { History } from "./history/history";
import {
  isWaitingResultReview,
  isWordsResultReview,
  ResultPage,
  ReturnedAgentGuidance,
  ReturnedPhoneView,
} from "./result-page";
import {
  hasTaskFiles,
  SeeDetailsLine,
  TaskFilesSection,
  TaskFolds,
} from "./task-sheet";
import type { TaskView } from "./use-task";
import {
  CanceledView,
  FailedActivityDetails,
  failedActivityCount,
  FailedView,
  hasNowBody,
  nowActivityCount,
  NowActivityDetails,
  NowView,
  PlannedView,
} from "./views";
import css from "./page.module.css";

function ResultComments({ view }: { view: TaskView }) {
  if (!view.resultComments) return null;
  return (
    <CommentsPanel
      record={view.resultComments}
      layout="result"
      phone={view.phone}
      labelId={view.resultCommentsHeading}
    />
  );
}

export function TaskBody({
  view,
  compact,
  wide = false,
  strip,
  phoneFull = false,
  questionWaiting = false,
  claimOffer,
  offerConnect,
  retry,
  checkOpen = false,
  onCheckOpenChange,
}: {
  view: TaskView;
  compact?: boolean;
  wide?: boolean;
  strip?: ReactNode;
  phoneFull?: boolean;
  questionWaiting?: boolean;
  claimOffer?: WaitingAction;
  offerConnect?: ReactNode;
  retry?: ReactNode;
  checkOpen?: boolean;
  onCheckOpenChange?: (open: boolean) => void;
}): ReactNode {
  const t = useTranslations();
  const fileToken = view.readingFileRequest?.token ?? 0;
  const resultPreviewFile =
    view.previewFile && view.onResultPage(view.previewFile)
      ? view.previewFile
      : null;
  const linkedCommentId = view.resultComments?.linkedCommentId;
  const [returnedResultOpen, setReturnedResultOpen] = useState(
    Boolean(resultPreviewFile || linkedCommentId),
  );
  const [seenLinkedComment, setSeenLinkedComment] = useState(linkedCommentId);
  if (linkedCommentId !== seenLinkedComment) {
    setSeenLinkedComment(linkedCommentId);
    if (linkedCommentId) setReturnedResultOpen(true);
  }
  const [seenCommentJump, setSeenCommentJump] = useState(view.commentJump);
  const [seenFileToken, setSeenFileToken] = useState(fileToken);
  const [seenPreviewFile, setSeenPreviewFile] = useState(resultPreviewFile);
  if (view.commentJump !== seenCommentJump) {
    setSeenCommentJump(view.commentJump);
    setReturnedResultOpen(true);
  }
  if (fileToken !== seenFileToken) {
    setSeenFileToken(fileToken);
    setReturnedResultOpen(true);
  }
  if (resultPreviewFile !== seenPreviewFile) {
    setSeenPreviewFile(resultPreviewFile);
    if (resultPreviewFile) setReturnedResultOpen(true);
  }
  const { kind } = view.scene;
  const wordsReview = isWordsResultReview(view);
  const actualFiles =
    view.files.length > 0 || (view.adding?.rows.length ?? 0) > 0;
  const filesInColumn =
    view.layout === "page" &&
    !view.phone &&
    !view.historyRequest &&
    !view.compareOpen &&
    !wordsReview &&
    hasTaskFiles(view);
  const showFiles = filesInColumn && !isWaitingResultReview(view);
  const files = showFiles ? <TaskFilesSection view={view} /> : null;
  const revealedReturned =
    returnedResultOpen || view.version !== view.latestVersion;
  if (kind === "result" || kind === "delivered") {
    if (
      phoneFull &&
      view.scene.status === "returned" &&
      !view.historyRequest &&
      !view.compareOpen &&
      !revealedReturned
    ) {
      return (
        <ReturnedPhoneView
          view={view}
          onOpenResult={() => {
            setReturnedResultOpen(true);
          }}
        />
      );
    }
    const useWideLayout =
      wide &&
      !wordsReview &&
      !filesInColumn &&
      !view.phone &&
      !view.historyRequest &&
      !view.compareOpen;
    return (
      <>
        {phoneFull &&
          view.scene.status === "returned" &&
          revealedReturned &&
          view.version === view.latestVersion &&
          !view.historyRequest &&
          !view.compareOpen && (
            <Button
              variant="ghost"
              size="touch"
              className={css.backToSummary}
              onClick={() => {
                setReturnedResultOpen(false);
                if (resultPreviewFile) view.closeFilePreview();
              }}
            >
              {t("web.tasks.taskPage.backToSummary")}
            </Button>
          )}
        {phoneFull && revealedReturned && !view.compareOpen && (
          <ReturnedAgentGuidance view={view} />
        )}
        {wide && filesInColumn && strip}
        <ResultPage
          view={view}
          wide={useWideLayout}
          strip={useWideLayout ? strip : undefined}
          folds={useWideLayout ? <TaskFolds view={view} /> : undefined}
          onCheckOpenChange={onCheckOpenChange}
        />
        {!view.historyRequest && !view.compareOpen && !checkOpen && (
          <>
            {files}
            {!view.phone && !useWideLayout && (
              <TaskFolds
                view={view}
                includeFiles={wordsReview ? actualFiles : !showFiles}
              />
            )}
            {!isWaitingResultReview(view) && !wordsReview && (
              <SeeDetailsLine view={view} />
            )}
          </>
        )}
        {view.historyRequest && <TaskHistory view={view} />}
      </>
    );
  }
  if (view.historyRequest) return <TaskHistory view={view} />;
  const failedRowCount =
    !view.phone && kind === "failed"
      ? failedActivityCount(t, view.content.failed, compact ? 3 : 2)
      : 0;
  const showNowActivity = questionWaiting && hasNowBody(view, view.content.now);
  const nowExtraCount = showNowActivity
    ? nowActivityCount(view, view.content.now)
    : 0;
  const activityExtra = showNowActivity ? (
    <NowActivityDetails view={view} content={view.content.now} />
  ) : failedRowCount > 0 ? (
    <FailedActivityDetails view={view} content={view.content.failed} />
  ) : undefined;
  const activityExtraCount = showNowActivity ? nowExtraCount : failedRowCount;
  const body = questionWaiting ? null : kind === "now" ? (
    <NowView
      view={view}
      content={view.content.now}
      compact={compact}
      phoneFull={phoneFull}
    />
  ) : kind === "failed" ? (
    <FailedView
      view={view}
      content={view.content.failed}
      phoneFull={phoneFull}
      retry={retry}
    />
  ) : kind === "canceled" ? (
    <CanceledView
      view={view}
      content={view.content.canceled}
      phoneFull={phoneFull}
    />
  ) : (
    <PlannedView
      view={view}
      content={view.content.planned}
      phoneFull={phoneFull}
      claimOffer={claimOffer}
      offerConnect={offerConnect}
    />
  );
  return (
    <>
      {body}
      {kind === "canceled" && !phoneFull && <ResultComments view={view} />}
      {files}
      {!view.phone && (
        <TaskFolds
          includeFiles={!showFiles}
          view={view}
          activityExtra={activityExtra}
          activityExtraCount={activityExtraCount}
        />
      )}
      {!phoneFull && <SeeDetailsLine view={view} />}
    </>
  );
}

function TaskHistory({ view }: { view: TaskView }) {
  if (!view.content.history?.length) return null;
  return (
    <div
      className={css.historySlot}
      data-replaying={Boolean(view.historyRequest) || undefined}
    >
      <History
        view={view}
        chapters={view.content.history}
        request={view.historyRequest}
      />
    </div>
  );
}

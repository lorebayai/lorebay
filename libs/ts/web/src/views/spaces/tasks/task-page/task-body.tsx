import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import { useState, type ReactNode } from "react";
import { CommentsPanel } from "../../comments/comments-panel";
import { History } from "./history/history";
import {
  isWaitingResultReview,
  ResultPage,
  ReturnedPhoneView,
} from "./result-page";
import { SeeDetailsLine, TaskFolds } from "./task-sheet";
import type { TaskView } from "./use-task";
import { CanceledView, FailedView, NowView, PlannedView } from "./views";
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
  claimOffer,
  offerConnect,
  retry,
}: {
  view: TaskView;
  compact?: boolean;
  wide?: boolean;
  strip?: ReactNode;
  phoneFull?: boolean;
  claimOffer?: WaitingAction;
  offerConnect?: ReactNode;
  retry?: ReactNode;
}): ReactNode {
  const t = useTranslations();
  const [returnedResultOpen, setReturnedResultOpen] = useState(false);
  const [initialCommentJump] = useState(() => view.commentJump);
  const [initialFileToken] = useState(
    () => view.readingFileRequest?.token ?? 0,
  );
  const { kind } = view.scene;
  const revealedReturned =
    returnedResultOpen ||
    view.version !== view.latestVersion ||
    view.commentJump > initialCommentJump ||
    (view.readingFileRequest?.token ?? 0) > initialFileToken;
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
      wide && !view.phone && !view.historyRequest && !view.compareOpen;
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
              }}
            >
              {t("web.tasks.taskPage.backToSummary")}
            </Button>
          )}
        <ResultPage
          view={view}
          wide={useWideLayout}
          strip={useWideLayout ? strip : undefined}
          folds={useWideLayout ? <TaskFolds view={view} /> : undefined}
        />
        {!view.historyRequest && !view.compareOpen && (
          <>
            {!view.phone && !useWideLayout && <TaskFolds view={view} />}
            {!isWaitingResultReview(view) && <SeeDetailsLine view={view} />}
          </>
        )}
        {view.historyRequest && <TaskHistory view={view} />}
      </>
    );
  }
  if (view.historyRequest) return <TaskHistory view={view} />;
  const body =
    kind === "now" ? (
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
      {!view.phone && <TaskFolds view={view} />}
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

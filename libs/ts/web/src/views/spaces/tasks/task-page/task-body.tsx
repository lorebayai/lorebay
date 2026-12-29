import { CommentsPanel } from "../../comments/comments-panel";
import type { ReactNode } from "react";
import { History } from "./history/history";
import { isWaitingResultReview, ResultPage } from "./result-page";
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
}: {
  view: TaskView;
  compact?: boolean;
  wide?: boolean;
  strip?: ReactNode;
}): ReactNode {
  const { kind } = view.scene;
  if (kind === "result" || kind === "delivered") {
    const useWideLayout =
      wide && !view.phone && !view.historyRequest && !view.compareOpen;
    return (
      <>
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
      <NowView view={view} content={view.content.now} compact={compact} />
    ) : kind === "failed" ? (
      <FailedView view={view} content={view.content.failed} />
    ) : kind === "canceled" ? (
      <CanceledView view={view} content={view.content.canceled} />
    ) : (
      <PlannedView view={view} content={view.content.planned} />
    );
  return (
    <>
      {body}
      {kind === "canceled" && <ResultComments view={view} />}
      {!view.phone && <TaskFolds view={view} />}
      {!(view.phone && (kind === "now" || kind === "failed")) && (
        <SeeDetailsLine view={view} />
      )}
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

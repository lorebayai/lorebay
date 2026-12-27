import { CommentsPanel } from "../../comments/comments-panel";
import type { ReactNode } from "react";
import { History } from "./history/history";
import { ResultPage } from "./result-page";
import type { TaskView } from "./use-task";
import {
  CanceledView,
  FailedView,
  NowView,
  outlineChapter,
  PlannedView,
  Subtasks,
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
}: {
  view: TaskView;
  compact?: boolean;
}): ReactNode {
  const { kind } = view.scene;
  if (kind === "result" || kind === "delivered")
    return (
      <>
        <ResultPage view={view} />
        {!view.historyRequest && !view.compareOpen && <Subtasks view={view} />}
        {view.historyRequest && <TaskHistory view={view} />}
      </>
    );
  if (view.historyRequest) return <TaskHistory view={view} />;
  const filesShown =
    view.tab === "files" &&
    (view.files.length > 0 || view.adding !== undefined);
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
      {view.tab !== "details" && !filesShown && <Subtasks view={view} />}
      {kind === "canceled" && view.tab !== "details" && !filesShown && (
        <ResultComments view={view} />
      )}
      {!(
        kind === "now" &&
        view.content.now &&
        outlineChapter(view) !== undefined
      ) && <TaskHistory view={view} />}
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

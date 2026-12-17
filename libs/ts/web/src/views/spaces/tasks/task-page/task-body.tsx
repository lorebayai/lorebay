import { ResultReview } from "../../requests/waiting-on-you/review-evidence";
import { CommentsPanel } from "../../comments/comments-panel";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "@lorebay/ui/tabs";
import type { ReactNode } from "react";
import { History } from "./history/history";
import { DetailsTab } from "./details-tab";
import { TaskFilesTab } from "./task-files-tab";
import { TestedTab } from "./tested-tab";
import type { TabId, TaskView } from "./use-task";
import {
  CanceledView,
  DeliveredWork,
  FailedView,
  NowView,
  outlineChapter,
  PlannedView,
} from "./views";
import { Work } from "./work";
import css from "./page.module.css";
import tabsCss from "./tabs.module.css";

const labels: Record<TabId, string> = {
  result: "Result",
  files: "Files",
  tested: "Tested",
  details: "Details",
};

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

function ResultTabs({ view, compact }: { view: TaskView; compact?: boolean }) {
  const shown = view.tabs;
  const sideHasReview =
    !compact &&
    !view.phone &&
    !view.embedded &&
    view.decisionAsk?.kind === "verdict" &&
    view.mode !== "changes" &&
    view.mode !== "decline";
  return (
    <Tabs
      className={css.tabsRoot}
      value={view.tab}
      onValueChange={(value) => {
        if (!value) return;
        if (value === "files" && view.tab === "result") view.closeFilePreview();
        view.setTab(value);
      }}
    >
      <TabsList className={css.tabs} aria-label="Result views">
        {shown.map((id) => (
          <TabsTab
            key={id}
            value={id}
            className={view.phone ? css.phoneTab : undefined}
          >
            {labels[id]}
          </TabsTab>
        ))}
        <TabsIndicator />
      </TabsList>
      {shown.includes("result") && (
        <TabsPanel value="result" className={css.panel} data-result="">
          {!view.historyRequest &&
            (view.scene.kind === "delivered" ? (
              <DeliveredWork view={view} content={view.content.delivered} />
            ) : (
              <Work
                view={view}
                compact={compact}
                documents={view.documents}
                fileComments={view.fileComments}
                reading={view.reading}
                showComments={view.showComments}
                onShowComments={view.setShowComments}
                onWhenAppeared={
                  view.content.history?.length ? view.whenAppeared : undefined
                }
              />
            ))}
          {!view.historyRequest && view.result && !sideHasReview && (
            <ResultReview
              review={view.result}
              phone={view.phone}
              navigation={view.navigation}
              spaceId={view.spaceId}
              renderCheckpoint={(checkpoint) => {
                const chapter = view.historyLocations?.[checkpoint];
                return chapter !== undefined &&
                  view.content.history?.some(
                    ({ number }) => number === chapter,
                  ) ? (
                  <button
                    type="button"
                    className={tabsCss.evidence}
                    onClick={() => {
                      view.openHistory(chapter);
                    }}
                  >
                    Checkpoint {chapter}
                  </button>
                ) : undefined;
              }}
            />
          )}
          {!view.historyRequest && <ResultComments view={view} />}
          <TaskHistory view={view} />
        </TabsPanel>
      )}
      <TabsPanel value="files" className={css.panel} keepMounted>
        <TaskFilesTab view={view} active={view.tab === "files"} />
      </TabsPanel>
      {shown.includes("tested") && (
        <TabsPanel value="tested" className={css.panel}>
          <TestedTab view={view} />
        </TabsPanel>
      )}
      <TabsPanel value="details" className={css.panel}>
        <DetailsTab view={view} />
      </TabsPanel>
    </Tabs>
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
    return <ResultTabs view={view} compact={compact} />;
  if (view.historyRequest) return <TaskHistory view={view} />;
  const filesShown = view.tab === "files" && view.files.length > 0;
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

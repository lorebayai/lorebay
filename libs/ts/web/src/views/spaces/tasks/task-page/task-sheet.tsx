"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { TaskFold } from "../tasks-list/task-fold";
import { DetailsTab } from "./details-tab";
import { History } from "./history/history";
import { PriorVerdict } from "./prior-verdict";
import { AsksCount } from "./result-page";
import { Facts } from "./task-facts";
import { TaskFilesTab } from "./task-files-tab";
import type { TaskView } from "./use-task";
import { resultChoices, VersionSwitcher } from "./version-switcher";
import { Subtasks, TaskStateDetails } from "./views";
import css from "./page.module.css";

export function TaskFolds({
  view,
  includeDetails = true,
  activityExtra,
  activityExtraCount = 0,
}: {
  view: TaskView;
  includeDetails?: boolean;
  activityExtra?: ReactNode;
  activityExtraCount?: number;
}) {
  const t = useTranslations();
  const [filesOpen, setFilesOpen] = useState(false);
  const [versionsOpen, setVersionsOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [activityChapter, setActivityChapter] = useState<number | undefined>(
    () => view.content.history?.at(-1)?.number,
  );
  const [boundaryWait, setBoundaryWait] = useState<{
    last: number;
    length: number;
  }>();
  const versionsRef = useRef<HTMLDivElement>(null);
  const activityRef = useRef<HTMLDivElement>(null);
  const detailsRef = useRef<HTMLDivElement>(null);
  const choices = resultChoices(view, t);
  const history = view.content.history;
  const historyCount = view.historyPage?.total ?? history?.length ?? 0;
  const latestChapterNumber = history?.at(-1)?.number;
  const loadedChapter =
    boundaryWait &&
    history &&
    history.length > boundaryWait.length &&
    activityChapter === boundaryWait.last
      ? history[boundaryWait.length]?.number
      : undefined;
  const effectiveActivityChapter =
    loadedChapter ?? activityChapter ?? latestChapterNumber;
  const { registerEarlierVersions } = view;
  const hasFiles = view.files.length > 0;
  const canAddOnly = !hasFiles && Boolean(view.adding?.onChoose);
  const showFiles = hasFiles || (view.adding?.rows.length ?? 0) > 0;
  const hasEarlierVerdicts = view.earlierVerdicts.length > 0;
  const hasEarlierVersions = choices.length > 1;
  const subtaskCount = view.content.subtasks?.items.length ?? 0;
  const hasMoreSubtasks = Boolean(view.content.subtasks?.more);
  const previewOutsideReader = Boolean(
    view.previewFile && !view.onResultPage(view.previewFile),
  );
  const effectiveFilesOpen = filesOpen || previewOutsideReader;

  useEffect(() => {
    if (view.detailsOpen && !view.phone) {
      detailsRef.current?.scrollIntoView({ block: "nearest" });
    }
  }, [view.detailsOpen, view.phone]);

  useEffect(() => {
    registerEarlierVersions(() => {
      setVersionsOpen(true);
      requestAnimationFrame(() => {
        versionsRef.current?.scrollIntoView({ block: "nearest" });
        versionsRef.current
          ?.querySelector<HTMLButtonElement>("button")
          ?.focus();
      });
    });
    return () => {
      registerEarlierVersions(null);
    };
  }, [registerEarlierVersions]);

  if (view.historyRequest) return null;

  return (
    <div className={css.folds}>
      {canAddOnly && view.adding?.onChoose && (
        <Button
          variant="ghost"
          size={view.buttonSize}
          onClick={view.adding.onChoose}
        >
          {t("web.tasks.taskPage.addFileAction")}
        </Button>
      )}
      {subtaskCount > 0 && (
        <TaskFold
          label={
            hasMoreSubtasks
              ? `${t("web.tasks.taskPage.subtasksLabel")} ${String(subtaskCount)}+`
              : t("web.tasks.taskPage.subtasksLabel")
          }
          count={hasMoreSubtasks ? undefined : subtaskCount}
        >
          <Subtasks view={view} />
        </TaskFold>
      )}
      {showFiles && (
        <TaskFold
          label={t("web.tasks.taskPage.filesTab")}
          count={view.files.length + (view.adding?.rows.length ?? 0)}
          open={effectiveFilesOpen}
          onOpenChange={(next) => {
            setFilesOpen(next);
            if (!next && previewOutsideReader) view.closeFilePreview();
          }}
        >
          <TaskFilesTab
            view={view}
            active={effectiveFilesOpen}
            adding={view.adding}
          />
        </TaskFold>
      )}
      {hasEarlierVersions && (
        <div ref={versionsRef} data-earlier-versions="">
          <TaskFold
            label={t("web.tasks.taskPage.earlierVersionsTitle")}
            count={choices.length - 1}
            open={versionsOpen}
            onOpenChange={setVersionsOpen}
          >
            <div className={css.foldBody}>
              <VersionSwitcher view={view} />
              {view.documents.some((doc) => !doc.singleVersion) && (
                <Button
                  variant="ghost"
                  size={view.buttonSize}
                  onClick={() => {
                    view.openCompare();
                  }}
                >
                  {t("web.tasks.taskPage.compareAction")}
                </Button>
              )}
            </div>
          </TaskFold>
        </div>
      )}
      {hasEarlierVerdicts && (
        <TaskFold
          label={t("web.tasks.taskReview.earlierVerdicts")}
          count={view.earlierVerdicts.length}
        >
          <div className={css.foldBody}>
            {view.earlierVerdicts.map((record) => (
              <PriorVerdict
                key={
                  record.id ?? `${String(record.version)}-${record.at ?? ""}`
                }
                record={record}
                buttonSize={view.buttonSize}
                onNotMe={view.takeBackVerdict(record.id)}
                notMePending={view.pendingTakeBackVerdictId === record.id}
              />
            ))}
          </div>
        </TaskFold>
      )}
      {(Boolean(activityExtra) ||
        (historyCount > 0 && history && latestChapterNumber !== undefined)) && (
        <div ref={activityRef}>
          <TaskFold
            label={t("web.tasks.taskPage.activityLabel")}
            count={
              historyCount > 0
                ? historyCount
                : activityExtraCount > 0
                  ? activityExtraCount
                  : undefined
            }
            open={historyOpen}
            onOpenChange={setHistoryOpen}
          >
            <div className={css.foldBody}>
              {activityExtra && (
                <div className={css.activitySection}>{activityExtra}</div>
              )}
              {historyCount > 0 &&
                history &&
                latestChapterNumber !== undefined && (
                  <>
                    {!activityExtra && view.scene.headline && (
                      <p className={css.headline}>
                        <q dir="auto">{view.scene.headline}</q>
                      </p>
                    )}
                    <History
                      view={
                        view.historyPage
                          ? {
                              ...view,
                              historyPage: {
                                ...view.historyPage,
                                onMore: () => {
                                  if (
                                    effectiveActivityChapter !== undefined &&
                                    effectiveActivityChapter ===
                                      latestChapterNumber
                                  ) {
                                    setActivityChapter(
                                      effectiveActivityChapter,
                                    );
                                    setBoundaryWait({
                                      last: effectiveActivityChapter,
                                      length: history.length,
                                    });
                                  }
                                  view.historyPage?.onMore();
                                },
                              },
                            }
                          : view
                      }
                      chapters={history}
                      request={
                        effectiveActivityChapter === undefined
                          ? undefined
                          : {
                              chapter: effectiveActivityChapter,
                              token: 0,
                            }
                      }
                      onSelectChapter={(chapter) => {
                        setBoundaryWait(undefined);
                        setActivityChapter(chapter);
                      }}
                      onClose={() => {
                        setHistoryOpen(false);
                        requestAnimationFrame(() => {
                          activityRef.current
                            ?.querySelector<HTMLButtonElement>("button")
                            ?.focus();
                        });
                      }}
                    />
                  </>
                )}
            </div>
          </TaskFold>
        </div>
      )}
      {includeDetails && !view.phone && (
        <div ref={detailsRef}>
          <TaskFold
            label={t("web.tasks.taskPage.detailsTab")}
            open={view.detailsOpen}
            onOpenChange={view.setDetailsOpen}
          >
            <div className={css.foldBody}>
              {view.notMeError && (
                <Notice tone="danger" role="alert">
                  {view.notMeError}
                </Notice>
              )}
              {(view.scene.kind === "result" ||
                view.scene.kind === "delivered") &&
                Boolean(view.reading?.places.length) && (
                  <div className={css.detailsAsks}>
                    <AsksCount view={view} />
                  </div>
                )}
              <Facts view={view} />
              <TaskStateDetails view={view} />
              <DetailsTab view={view} />
            </div>
          </TaskFold>
        </div>
      )}
    </div>
  );
}

export function SeeDetailsLine({ view }: { view: TaskView }) {
  const t = useTranslations();
  if (!view.phone) return null;
  return (
    <button
      type="button"
      className={css.foldTrigger}
      data-see-details=""
      onClick={() => {
        view.setDetailsOpen(true);
      }}
    >
      {t("web.tasks.taskPage.seeDetails")}
    </button>
  );
}

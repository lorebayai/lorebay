"use client";

import { useTranslations } from "#translator";
import { ChevronRight } from "lucide-react";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { Notice } from "@lorebay/ui/notice";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { TaskFold, TaskFoldLabel } from "../tasks-list/task-fold";
import { StandingVerdictLine } from "./task-header";
import { DetailsTab, EarlierVerdictsFold } from "./details-tab";
import { History } from "./history/history";
import { AsksCount } from "./result-page";
import { Facts } from "./task-facts";
import { TaskFilesTab } from "./task-files-tab";
import type { TaskView } from "./use-task";
import { resultChoices, VersionSwitcher } from "./version-switcher";
import { Subtasks, TaskStateDetails } from "./views";
import css from "./page.module.css";

export function hasTaskFiles(view: TaskView) {
  return Boolean(
    view.files.length || view.adding?.rows.length || view.adding?.onChoose,
  );
}

export function TaskFilesSection({ view }: { view: TaskView }) {
  const t = useTranslations();
  return (
    <section data-files-open="">
      <TaskFilesTab
        view={view}
        active
        adding={view.adding}
        heading={t("web.tasks.taskPage.filesTab")}
      />
    </section>
  );
}

export function TaskFolds({
  view,
  includeDetails = true,
  includeFiles = true,
  onShowFiles,
  activityExtra,
  activityExtraCount = 0,
}: {
  view: TaskView;
  includeDetails?: boolean;
  includeFiles?: boolean;
  onShowFiles?: () => void;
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
  const showFiles = includeFiles && hasTaskFiles(view);
  const fileCount = view.files.length + (view.adding?.rows.length ?? 0);
  const filesLabel = t("web.tasks.taskPage.filesTab");
  const hasEarlierVersions = choices.length > 1;
  const subtaskCount = view.content.subtasks?.items.length ?? 0;
  const hasMoreSubtasks = Boolean(view.content.subtasks?.more);
  const previewOutsideReader = Boolean(
    view.previewFile && !view.onResultPage(view.previewFile),
  );
  const uploadCount = view.adding?.rows.length ?? 0;
  const prevUploadCount = useRef(uploadCount);
  useEffect(() => {
    if (uploadCount > prevUploadCount.current) setFilesOpen(true);
    prevUploadCount.current = uploadCount;
  }, [uploadCount]);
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
    <div className={css.folds} data-task-files-fold={showFiles || undefined}>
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
      {showFiles && onShowFiles && (
        <Button
          variant="ghost"
          size="touch"
          className={css.filesTrigger}
          data-show-task-files=""
          onClick={onShowFiles}
        >
          <span className={css.filesTriggerContent}>
            <TaskFoldLabel label={filesLabel} count={fileCount || undefined} />
            <Icon icon={ChevronRight} />
          </span>
        </Button>
      )}
      {showFiles && !onShowFiles && (
        <TaskFold
          label={filesLabel}
          count={fileCount}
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
            <div
              className={css.versionControls}
              data-phone={view.phone || undefined}
            >
              <VersionSwitcher view={view} align="start" />
              {view.documents.some((doc) => !doc.singleVersion) && (
                <Button
                  variant="ghost"
                  size={view.phone ? "touch" : "md"}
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
      <EarlierVerdictsFold view={view} />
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
            <div className={css.detailsBody} data-task-details="">
              {view.scene.verdictChannel !== undefined && (
                <p>
                  <StandingVerdictLine view={view} />
                </p>
              )}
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
              <Facts view={view} omitIds={["goal"]} showKeys />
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

"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { useEffect, useRef, useState } from "react";
import { TaskFold } from "../tasks-list/task-fold";
import { DetailsTab } from "./details-tab";
import { History } from "./history/history";
import { PriorVerdict } from "./prior-verdict";
import { Facts } from "./task-facts";
import { TaskFilesTab } from "./task-files-tab";
import type { TaskView } from "./use-task";
import { resultChoices, VersionSwitcher } from "./version-switcher";
import { Subtasks, TaskStateDetails } from "./views";
import css from "./page.module.css";

export function TaskFolds({ view }: { view: TaskView }) {
  const t = useTranslations();
  const [filesOpen, setFilesOpen] = useState(false);
  const [historyOpen, setHistoryOpen] = useState(false);
  const detailsRef = useRef<HTMLDivElement>(null);
  const choices = resultChoices(view, t);
  const history = view.content.history;
  const historyCount = view.historyPage?.total ?? history?.length ?? 0;
  const hasFiles = view.files.length > 0;
  const canAddOnly = !hasFiles && Boolean(view.adding?.onChoose);
  const showFiles = hasFiles || (view.adding?.rows.length ?? 0) > 0;
  const hasEarlier = view.earlierVerdicts.length > 0 || choices.length > 1;
  const subtaskCount = view.content.subtasks?.items.length ?? 0;

  useEffect(() => {
    if (view.detailsOpen && !view.phone) {
      detailsRef.current?.scrollIntoView({ block: "nearest" });
    }
  }, [view.detailsOpen, view.phone]);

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
          label={t("web.tasks.taskPage.subtasksLabel")}
          count={subtaskCount}
        >
          <Subtasks view={view} />
        </TaskFold>
      )}
      {showFiles && (
        <TaskFold
          label={t("web.tasks.taskPage.filesTab")}
          count={view.files.length + (view.adding?.rows.length ?? 0)}
          open={filesOpen}
          onOpenChange={setFilesOpen}
        >
          <TaskFilesTab view={view} active={filesOpen} adding={view.adding} />
        </TaskFold>
      )}
      {hasEarlier && (
        <TaskFold
          label={t("web.tasks.taskReview.earlierVerdicts")}
          count={view.earlierVerdicts.length || choices.length}
        >
          <div className={css.foldBody}>
            {choices.length > 1 && <VersionSwitcher view={view} />}
            {view.earlierVerdicts.map((record) => (
              <PriorVerdict
                key={
                  record.id ?? `${String(record.version)}-${record.at ?? ""}`
                }
                record={record}
              />
            ))}
          </div>
        </TaskFold>
      )}
      {historyCount > 0 && history && (
        <TaskFold
          label={t("web.tasks.taskPage.activityLabel")}
          count={historyCount}
          open={historyOpen}
          onOpenChange={setHistoryOpen}
        >
          <div className={css.foldBody}>
            {view.scene.headline && (
              <p className={css.headline}>
                <q dir="auto">{view.scene.headline}</q>
              </p>
            )}
            <History view={view} chapters={history} />
          </div>
        </TaskFold>
      )}
      {!view.phone && (
        <div ref={detailsRef}>
          <TaskFold
            label={t("web.tasks.taskPage.detailsTab")}
            open={view.detailsOpen}
            onOpenChange={view.setDetailsOpen}
          >
            <div className={css.foldBody}>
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
      onClick={() => {
        view.setDetailsOpen(true);
      }}
    >
      {t("web.tasks.taskPage.seeDetails")}
    </button>
  );
}

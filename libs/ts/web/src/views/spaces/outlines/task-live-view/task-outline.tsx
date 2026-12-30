"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  GoalOutline,
  type Chapter,
  type RoadActor,
  type TaskOutlineProps,
} from "@lorebay/ui/goal-live-road";
import { ChevronRight } from "lucide-react";
import { useState } from "react";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import { TaskFold } from "../../tasks/tasks-list/task-fold";
import { OutlineCardMenu } from "../outline-menu";
import { ChapterBody } from "./chapter-body";
import {
  checkpointTally,
  isStopped,
  type TaskLiveChapter,
  type TaskLiveScene,
} from "./model";
import { TaskNow, TaskShelf, type OpenTaskRecord } from "./task-now";
import css from "./task-live-view.module.css";

export function TaskOutline({
  scene,
  chapters,
  byId,
  actor,
  phone,
  open,
  active,
  atEarlier,
  onChapter,
  onOpenChapter,
  order,
  onOrderChange,
  more,
}: {
  scene: TaskLiveScene;
  chapters: readonly Chapter[];
  byId: ReadonlyMap<string, TaskLiveChapter>;
  actor: (name: string) => RoadActor;
  phone: boolean;
  open: OpenTaskRecord;
  active?: string;
  atEarlier: boolean;
  onChapter: (id?: string) => void;
  onOpenChapter: (id?: string) => void;
  spaceId?: string;
  webBase?: string;
  navigation?: SceneNavigation["navigation"];
  onNavigate?: (href: string) => void;
  onCopyLink?: (href: string) => void;
} & Pick<TaskOutlineProps["task"], "order" | "onOrderChange" | "more">) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(true);
  const latest = scene.chapters.at(-1);
  // A phone reads one chapter at a time.
  const latestOpen =
    phone && active ? latest?.id === active : expanded || latest?.id === active;
  const anchor = latest?.records[0];

  const chapterActions = (chapter: TaskLiveChapter) => {
    const index = scene.chapters.findIndex(({ id }) => id === chapter.id);
    const previous = index > 0 ? scene.chapters[index - 1] : undefined;
    const next =
      index >= 0 && index < scene.chapters.length - 1
        ? scene.chapters[index + 1]
        : undefined;
    return (
      <div className={css.chapterNav}>
        <Button
          variant="ghost"
          size={phone ? "touch" : "page-action"}
          onClick={() => {
            open({ kind: "chapter", id: chapter.id });
          }}
        >
          {t("web.outlines.menu.openChapter")}
        </Button>
        {previous && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "page-action"}
            onClick={() => {
              onOpenChapter(previous.id);
            }}
          >
            {t("web.outlines.menu.previousChapter")}
          </Button>
        )}
        {next && (
          <Button
            variant="ghost"
            size={phone ? "touch" : "page-action"}
            onClick={() => {
              if (next.id === latest?.id) {
                setExpanded(true);
                onOpenChapter(undefined);
                return;
              }
              onOpenChapter(next.id);
            }}
          >
            {t("web.outlines.menu.nextChapter")}
          </Button>
        )}
      </div>
    );
  };

  const chapterBody = (chapter: TaskLiveChapter) => (
    <>
      <ChapterBody
        chapter={chapter}
        actor={actor}
        open={open}
        childrenAtChapter={scene.children.filter(
          ({ chapter: id }) => id === chapter.id,
        )}
      />
      {phone && chapterActions(chapter)}
    </>
  );

  return (
    <GoalOutline
      task={{
        chapters,
        active:
          active && active !== latest?.id && byId.has(active)
            ? active
            : undefined,
        atEarlier,
        phone,
        onChapter,
        order,
        onOrderChange,
        more,
        current: latest && (
          <>
            <OutlineCardMenu>
              <TaskNow
                scene={scene}
                chapter={latest}
                actor={actor}
                open={open}
                onDetail={() => {
                  // On a phone, opening the latest closes the earlier one.
                  if (active === latest.id || (phone && !latestOpen))
                    onChapter(undefined);
                  setExpanded(!latestOpen);
                }}
                incoming={false}
                outline
              />
            </OutlineCardMenu>
            {latestOpen && chapterBody(latest)}
            {scene.canSuggest && !isStopped(scene) && anchor && (
              <Button
                className={css.outlineSuggest}
                size="page-action"
                density="compact"
                variant="ghost"
                trailingIcon={ChevronRight}
                onClick={() => {
                  open({
                    kind: "suggest",
                    id: anchor.id,
                    revision: anchor.revision,
                  });
                }}
              >
                {t("web.outlines.task.suggestEllipsis")}
              </Button>
            )}
          </>
        ),
        renderChapter: (chapter) => {
          const record = byId.get(chapter.id);
          return record && chapterBody(record);
        },
        tally: (chapter) => {
          const record = byId.get(chapter.id);
          return record
            ? checkpointTally(t, record) || t("web.outlines.task.noRecordsYet")
            : "";
        },
        shelf:
          scene.files.length > 0 ? (
            <TaskFold
              label={t("web.outlines.menu.latestFiles")}
              count={scene.files.length}
            >
              <TaskShelf
                scene={scene}
                actor={actor(scene.agent)}
                open={open}
                outline
              />
            </TaskFold>
          ) : undefined,
      }}
    />
  );
}

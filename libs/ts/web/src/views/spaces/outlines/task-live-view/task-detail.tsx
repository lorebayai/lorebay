import { useTranslations } from "#translator";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  DetailAction,
  DetailChapterAction,
  DetailSurface,
  type RoadActor,
} from "@lorebay/ui/goal-live-road";
import { ChapterBody } from "./chapter-body";
import type { TaskLiveChapter, TaskLiveScene } from "./model";
import type { OpenTaskRecord } from "./task-now";

export function TaskDetail({
  scene,
  chapter,
  compact,
  actor,
  open,
  onChapter,
}: {
  scene: TaskLiveScene;
  chapter: TaskLiveChapter;
  compact: boolean;
  actor: (name: string, harness?: string) => RoadActor;
  open: OpenTaskRecord;
  onChapter: (id: string) => void;
}) {
  const t = useTranslations();
  const index = scene.chapters.findIndex(({ id }) => id === chapter.id);
  const previous = scene.chapters[index - 1];
  const next = scene.chapters[index + 1];
  return (
    <DetailSurface
      variant="task-checkpoint"
      data-open-chapter={chapter.id}
      heading={{
        title: chapter.title,
        context: <time>{chapter.time}</time>,
        actions: (
          <>
            <DetailAction
              variant="ghost"
              size="page-action"
              density="compact"
              trailingIcon={ChevronRight}
              onClick={() => {
                open({ kind: "chapter", id: chapter.id });
              }}
            >
              {t("web.outlines.menu.openChapter")}
            </DetailAction>
            <DetailChapterAction
              size="page-action"
              label={t("web.outlines.menu.previousChapter")}
              icon={ChevronLeft}
              disabled={!previous}
              onClick={() => {
                if (previous) onChapter(previous.id);
              }}
            />
            <DetailChapterAction
              size="page-action"
              label={t("web.outlines.menu.nextChapter")}
              icon={ChevronRight}
              disabled={!next}
              onClick={() => {
                if (next) onChapter(next.id);
              }}
            />
          </>
        ),
      }}
    >
      <ChapterBody
        chapter={chapter}
        childrenAtChapter={[]}
        actor={actor}
        open={open}
        preview={compact ? 1 : 2}
      />
    </DetailSurface>
  );
}

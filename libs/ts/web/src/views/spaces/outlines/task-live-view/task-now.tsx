import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import {
  LatestFilesShelf,
  NowChapterCard,
  RecordMark,
  TaskRow,
  TaskSteps,
  type RoadActor,
  type ShelfFile,
} from "@lorebay/ui/goal-live-road";
import { ChevronRight } from "lucide-react";
import type { ReactNode } from "react";
import { OutlineActionRow } from "../outline-menu";
import { recordSelection } from "./chapter-body";
import {
  isStopped,
  type TaskLiveChapter,
  type TaskLiveFile,
  type TaskLiveRecord,
  type TaskLiveScene,
  type TaskLiveSelection,
} from "./model";
import css from "./task-live-view.module.css";

export type OpenTaskRecord = (
  selection: TaskLiveSelection,
  origin?: HTMLElement,
) => void;

function previewOf(file: TaskLiveFile): FileThumbnailPreview {
  return {
    kind: "cover",
    file: {
      ...file,
      image: file.asset?.thumbnail ?? file.asset?.url,
      monogram: file.sourceMark,
    },
  };
}

export function TaskFileCover({ file }: { file: TaskLiveFile }) {
  return <FileThumbnail preview={previewOf(file)} draft={file.draft} />;
}

export function TaskShelf({
  scene,
  actor,
  open,
  outline,
  fileAction,
  proposalAction,
}: {
  scene: TaskLiveScene;
  actor: RoadActor;
  open: OpenTaskRecord;
  outline?: boolean;
  fileAction?: (file: ShelfFile) => ReactNode;
  proposalAction?: ReactNode;
}) {
  const t = useTranslations();
  const files = scene.files.filter(({ group }) => group !== "support");
  return (
    <LatestFilesShelf
      files={files.map((file) => ({ ...file, preview: previewOf(file) }))}
      supporting={scene.files.length - files.length}
      empty={
        isStopped(scene)
          ? t("web.outlines.task.noFilesAdded")
          : t.rich("web.outlines.now.filesAppearHere", {
              name: actor.name,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })
      }
      proposal={scene.proposal}
      outline={outline}
      fileAction={fileAction}
      proposalAction={proposalAction}
      onOpen={() => {
        open({ kind: "files" });
      }}
      onFile={(id) => {
        open({ kind: "file", id });
      }}
      onProposal={() => {
        open({ kind: "proposal" });
      }}
    />
  );
}

export function TaskNow({
  scene,
  chapter,
  actor,
  open,
  onDetail,
  incoming,
  outline,
  suggest,
  recordAction,
}: {
  scene: TaskLiveScene;
  chapter: TaskLiveChapter;
  actor: (name: string) => RoadActor;
  open: OpenTaskRecord;
  onDetail: () => void;
  incoming: boolean;
  outline?: boolean;
  suggest?: boolean;
  recordAction?: (record: TaskLiveRecord) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const waiting = scene.children.filter((child) => child.status === "Waiting");
  const failed = scene.children.filter((child) => child.status === "Failed");
  const waitingOn = waiting[0]?.waitingOn;
  const visibleRecords = chapter.records.filter(
    ({ kind }) => kind === "answer" || kind === "proposal",
  );
  const anchor = chapter.records[0];
  const stopped = isStopped(scene) || scene.status === "Quiet";
  const canSuggest =
    scene.canSuggest &&
    (scene.status === "Working" || scene.status === "Quiet");
  return (
    <NowChapterCard
      title={chapter.title}
      label={t(
        stopped
          ? "web.outlines.now.lastCheckpoint"
          : scene.status === "To review"
            ? "web.outlines.now.latestCheckpoint"
            : "web.outlines.now.now",
      )}
      onOpen={onDetail}
      outline={outline}
      taskCheckpoint={{ incoming }}
    >
      <p className={css.nowMeta}>
        {stopped ? (
          chapter.time
        ) : (
          <>
            <span>
              {t("web.outlines.now.elapsedIn", { age: scene.liveAge })}
            </span>
            <span>
              {t("web.outlines.now.updatedAt", { when: scene.updated })}
            </span>
          </>
        )}
      </p>
      {scene.steps && !stopped && (
        <div className={css.nowRow}>
          <span>
            {t.rich("web.outlines.now.agentSteps", {
              agent: scene.agent,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          <TaskSteps {...scene.steps} />
        </div>
      )}
      {scene.status === "To review" && (
        <div className={css.nowRow}>
          <span>
            {t("web.outlines.now.filesForReview", {
              count: scene.files.filter(({ group }) => group === "review")
                .length,
            })}
          </span>
          <span>
            {scene.version !== undefined &&
              t("web.outlines.task.version", {
                version: format.number(scene.version),
              })}
          </span>
        </div>
      )}
      {waiting.length > 0 && (
        <div className={css.childFact}>
          {waitingOn
            ? t.rich("web.outlines.now.childTasksWaitingOn", {
                count: waiting.length,
                person: () => (
                  <>
                    <RecordMark actor={actor(waitingOn)} size="xs" />
                    <span>{waitingOn}</span>
                  </>
                ),
              })
            : t("web.outlines.now.childTasksWaiting", {
                count: waiting.length,
              })}
        </div>
      )}
      {failed.length > 0 && (
        <div className={css.childFact}>
          {t("web.outlines.now.childTasksFailed", { count: failed.length })}
        </div>
      )}
      {scene.verdict === "returned" && scene.verdictBy && (
        <div className={css.verdict}>
          <span className={css.verdictByline}>
            <RecordMark actor={actor(scene.verdictBy)} size="xs" />
            <span>{scene.verdictBy}</span>
            <span className={css.verdictLabel}>
              {t("web.outlines.now.requestedChanges")}
            </span>
          </span>
          <p>{scene.verdictReason}</p>
        </div>
      )}
      {suggest && canSuggest && anchor && (
        <Button
          className={css.suggest}
          variant="ghost"
          size="page-action"
          density="compact"
          trailingIcon={ChevronRight}
          onClick={() => {
            open({ kind: "suggest", id: anchor.id, revision: anchor.revision });
          }}
        >
          {t("web.outlines.task.suggestEllipsis")}
        </Button>
      )}
      {isStopped(scene) && scene.reason && (
        <p className={css.muted}>{scene.reason}</p>
      )}
      {visibleRecords.map((record) => (
        <OutlineActionRow key={record.id} action={recordAction?.(record)}>
          <TaskRow
            thing={{
              id: record.id,
              kind: "decided",
              title: record.title,
              line: record.detail ?? "",
            }}
            detail
            outcome={record.mark}
            onClick={() => {
              open(recordSelection(record));
            }}
          />
        </OutlineActionRow>
      ))}
    </NowChapterCard>
  );
}

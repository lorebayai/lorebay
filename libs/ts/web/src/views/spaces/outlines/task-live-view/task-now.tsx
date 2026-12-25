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
  count,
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
  const files = scene.files.filter(({ group }) => group !== "support");
  return (
    <LatestFilesShelf
      files={files.map((file) => ({ ...file, preview: previewOf(file) }))}
      supporting={scene.files.length - files.length}
      empty={
        isStopped(scene)
          ? "No files were added."
          : `${actor.name}’s files will appear here.`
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
  const waiting = scene.children.filter((child) => child.status === "Waiting");
  const failed = scene.children.filter((child) => child.status === "Failed");
  const waitingOn = waiting[0]?.waitingOn;
  const visibleRecords = chapter.records.filter(
    ({ kind }) => kind === "answer" || kind === "proposal",
  );
  const anchor = chapter.records[0];
  return (
    <NowChapterCard
      title={chapter.title}
      label={
        isStopped(scene)
          ? "Last checkpoint"
          : scene.status === "To review"
            ? "Latest checkpoint"
            : "Now"
      }
      onOpen={onDetail}
      outline={outline}
      taskCheckpoint={{ incoming }}
    >
      <p className={css.nowMeta}>
        {isStopped(scene) ? (
          chapter.time
        ) : (
          <>
            <span>{scene.liveAge} in</span>
            <span>Updated {scene.updated}</span>
          </>
        )}
      </p>
      {scene.steps && !isStopped(scene) && (
        <div className={css.nowRow}>
          <span>{scene.agent}’s steps</span>
          <TaskSteps {...scene.steps} />
        </div>
      )}
      {scene.status === "To review" && (
        <div className={css.nowRow}>
          <span>
            {count(
              scene.files.filter(({ group }) => group === "review").length,
              "file",
            )}{" "}
            for review
          </span>
          <span>Version {scene.version}</span>
        </div>
      )}
      {waiting.length > 0 && (
        <div className={css.childFact}>
          <span>
            {count(waiting.length, "child task")} waiting{waitingOn && " on"}
          </span>
          {waitingOn && (
            <>
              <RecordMark actor={actor(waitingOn)} size="xs" />
              <span>{waitingOn}</span>
            </>
          )}
        </div>
      )}
      {failed.length > 0 && (
        <div className={css.childFact}>
          {count(failed.length, "child task")} failed
        </div>
      )}
      {scene.verdict === "returned" && scene.verdictBy && (
        <div className={css.verdict}>
          <span className={css.verdictByline}>
            <RecordMark actor={actor(scene.verdictBy)} size="xs" />
            <span>{scene.verdictBy}</span>
            <span className={css.verdictLabel}>Requested changes</span>
          </span>
          <p>{scene.verdictReason}</p>
        </div>
      )}
      {suggest && scene.status === "Working" && scene.canSuggest && anchor && (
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
          Suggest…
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

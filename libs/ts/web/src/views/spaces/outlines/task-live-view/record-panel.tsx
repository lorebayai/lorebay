import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { fileAtVersion, fileDetail } from "./files-panel";
import { laneFor, type TaskLiveRecord } from "./model";
import type { TaskPanelContext } from "./panel-context";
import { PanelFrame } from "./panel-frame";
import { PersonLine } from "../goal-live-view/request-panel";
import { TaskFileCover } from "./task-now";
import css from "./task-panel.module.css";

export function SelectedRecordPanel({
  view,
  record,
}: {
  view: TaskPanelContext;
  record: TaskLiveRecord;
}) {
  const t = useTranslations();
  const { scene } = view;
  const request = scene.requests.find(({ id }) => id === record.id);
  const test = scene.tested.find(({ id }) => id === record.id);
  const related = record.linkTo ? view.latest.get(record.linkTo) : undefined;
  const files = [...new Set([record.fileId, test?.evidence])].flatMap((id) => {
    const file = id && view.files.get(id);
    return file
      ? [
          fileAtVersion(
            file,
            record.kind === "file" ? record.revision : undefined,
          ),
        ]
      : [];
  });
  const line = [laneFor(record.kind), record.mark].filter(Boolean).join(" · ");
  return (
    <PanelFrame
      view={view}
      title={record.title}
      context={
        <PersonLine
          name={record.actor}
          actor={view.actor(record.actor, record.harness)}
        >
          {" "}
          · {record.when}
        </PersonLine>
      }
      actions={
        scene.canSuggest &&
        !scene.terminal &&
        record.kind !== "break" && (
          <Button
            size="page-action"
            density="compact"
            onClick={() => {
              view.open({
                kind: "suggest",
                id: record.id,
                revision: record.revision,
              });
            }}
          >
            Suggest to {scene.agent}
          </Button>
        )
      }
    >
      {line && <p>{line}</p>}
      {record.detail && <p>{test?.words ?? record.detail}</p>}
      {record.deadEnd && (
        <section className={css.group}>
          <h3>Dead end</h3>
          <p>{record.deadEnd}</p>
        </section>
      )}
      {files.length > 0 && (
        <RecordList>
          {files.map((file) => (
            <RecordRow
              key={file.id}
              title={file.title}
              line={test ? file.filename : fileDetail(t, file)}
              mark={<TaskFileCover file={file} />}
              onClick={() => {
                view.open({ kind: "file", id: file.id, version: file.version });
              }}
            />
          ))}
        </RecordList>
      )}
      {related && (
        <section className={css.group}>
          <h3>Related record</h3>
          <RecordList>
            <RecordRow
              title={related.record.title}
              line={`Chapter ${related.chapter.id} · ${related.chapter.title}`}
              onClick={() => {
                view.open({
                  kind: "record",
                  id: related.record.id,
                  revision: related.record.revision,
                });
              }}
            />
          </RecordList>
        </section>
      )}
      {request && (
        <RecordList>
          <RecordRow
            title={request.title}
            onClick={() => {
              view.open({ kind: "request", id: request.id });
            }}
          />
        </RecordList>
      )}
      <p className={css.muted}>
        {record.id} · Revision&nbsp;{record.revision}
      </p>
    </PanelFrame>
  );
}

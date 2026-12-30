import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { fileAtVersion, fileDetail } from "./files-panel";
import {
  evidenceFile,
  isolateText,
  laneFor,
  laneLabel,
  type TaskLiveRecord,
} from "./model";
import type { TaskPanelContext } from "./panel-context";
import { PageLink, PanelFrame, RecordRevision } from "./panel-frame";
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
  const test = scene.tested.find(
    ({ id }) => id === (record.testId ?? record.id),
  );
  const related = record.linkTo ? view.latest.get(record.linkTo) : undefined;
  const resolvedFiles = [
    ...new Map(
      [
        ...[record.fileId, test?.outcomeEvidence].flatMap((id) => {
          const file = id ? view.files.get(id) : undefined;
          return file ? [file] : [];
        }),
        ...[test?.evidence, test && record.detail].flatMap((id) => {
          const file = evidenceFile(view.files, test, id);
          return file ? [file] : [];
        }),
      ].map((file) => [
        file.id,
        fileAtVersion(
          file,
          record.kind === "file" ? record.revision : undefined,
        ),
      ]),
    ).values(),
  ];
  const files = resolvedFiles;
  const fileKeys = new Set(
    files.flatMap((file) =>
      file.filename ? [file.id, file.filename] : [file.id],
    ),
  );
  const decidingEvidence =
    test?.outcomeEvidence &&
    !fileKeys.has(test.outcomeEvidence) &&
    (test.state !== "claimed" ||
      Boolean(test.words) ||
      test.outcomeEvidence !== test.evidence)
      ? test.outcomeEvidence
      : undefined;
  const originalEvidence = test?.evidenceTombstone
    ? [
        test.evidenceFileKey
          ? `${test.evidenceFileKey} · ${test.evidenceTombstone}`
          : test.evidenceTombstone,
      ]
    : test
      ? [...new Set([record.detail, test.evidence])].filter(
          (value): value is string =>
            value !== undefined &&
            value !== "" &&
            !fileKeys.has(value) &&
            value !== decidingEvidence,
        )
      : [];
  const separateOriginal = Boolean(
    decidingEvidence ||
    (test?.words && test.state !== "claimed" && test.state !== "unchecked"),
  );
  const lane = laneFor(record.kind);
  const line = [lane && laneLabel(t, lane), test?.stateLine ?? record.mark]
    .filter(Boolean)
    .join(" · ");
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
            {t("web.outlines.menu.suggestTo", {
              agent: isolateText(scene.agent),
            })}
          </Button>
        )
      }
    >
      {line && <p>{line}</p>}
      {test && (test.words || decidingEvidence) ? (
        <div className={css.group}>
          {test.who && (
            <PersonLine
              name={test.who}
              actor={view.actor(test.who, test.harness)}
            >
              {test.when && test.whenKind !== "claimed_pass"
                ? ` · ${test.when}`
                : null}
            </PersonLine>
          )}
          {test.words && <p dir="auto">{test.words}</p>}
          {decidingEvidence && (
            <section className={css.group}>
              <h3>{t("web.outlines.result.evidence")}</h3>
              <p dir="auto">{decidingEvidence}</p>
            </section>
          )}
        </div>
      ) : (
        !test && record.detail && <p dir="auto">{record.detail}</p>
      )}
      {originalEvidence.length > 0 && (
        <section className={css.group}>
          <h3>
            {t(
              separateOriginal
                ? "web.outlines.record.originalEvidence"
                : "web.outlines.result.evidence",
            )}
          </h3>
          {originalEvidence.map((item) => (
            <p key={item} dir="auto">
              {item}
            </p>
          ))}
        </section>
      )}
      {record.deadEnd && (
        <section className={css.group}>
          <h3>{t("web.outlines.record.deadEnd")}</h3>
          <p dir="auto">{record.deadEnd}</p>
        </section>
      )}
      {files.length > 0 && (
        <RecordList>
          {files.map((file) => (
            <RecordRow
              key={file.id}
              title={file.title}
              line={
                test
                  ? file.filename
                  : [fileDetail(t, file), file.cantOpenNotice]
                      .filter(Boolean)
                      .join(" · ")
              }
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
          <h3>{t("web.outlines.record.relatedRecord")}</h3>
          <RecordList>
            <RecordRow
              title={related.record.title}
              line={t("web.outlines.record.chapterLine", {
                id: related.chapter.id,
                title: isolateText(related.chapter.title),
              })}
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
      {record.keyHref && (
        <PageLink href={record.keyHref} navigate={view.onNavigate}>
          {t("web.outlines.menu.openRequest")}
        </PageLink>
      )}
      <p className={css.muted}>
        <RecordRevision view={view} record={record} />
      </p>
    </PanelFrame>
  );
}

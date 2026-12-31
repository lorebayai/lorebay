import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { RecordList, RecordRow } from "@lorebay/ui/goal-live-road";
import { Link } from "@lorebay/ui/link";
import {
  allowedRouteHref,
  allowedSourceHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { Icon } from "@lorebay/ui/icon";
import { Paper } from "@lorebay/ui/result-reader";
import { ArrowUpRight, Download } from "lucide-react";
import { fileDownload } from "../../tasks/task-page/file-download";
import { FileWarning } from "../../tasks/task-page/files-tab";
import { fileKindName, versionText } from "../../tasks/task-page/files-model";
import type { TaskLiveFile } from "./model";
import { isStopped } from "./model";
import type { TaskPanelContext } from "./panel-context";
import { PageLink, PanelFrame } from "./panel-frame";
import { TaskFileCover } from "./task-now";
import css from "./task-panel.module.css";

export function fileDetail(t: Translate, file: TaskLiveFile) {
  return [
    versionText(t, file),
    file.asOf && t("web.outlines.files.asOf", { when: file.asOf }),
  ]
    .filter(Boolean)
    .join(" · ");
}

export function fileAtVersion(
  file: TaskLiveFile,
  version?: number,
): TaskLiveFile {
  if (version === undefined || file.version === version) return file;
  const saved = file.versions.find((item) => item.version === version)?.record;
  const versions = file.versions.filter((item) => item.version <= version);
  if (saved) return { ...saved, version, versions };
  if (file.version === undefined && file.kind === "link" && file.url)
    return { ...file, download: undefined };
  return {
    id: file.id,
    spaceId: file.spaceId,
    taskId: file.taskId,
    title: file.title,
    kind: file.kind,
    group: file.group,
    version,
    versions,
    summary: "",
    preview: "none",
  };
}

export function FileRows({
  files,
  view,
}: {
  files: readonly TaskLiveFile[];
  view: TaskPanelContext;
}) {
  const t = useTranslations();
  return (
    <RecordList>
      {files.map((file) => (
        <RecordRow
          key={file.id}
          title={file.title}
          line={[fileDetail(t, file), file.summary, file.cantOpenNotice]
            .filter(Boolean)
            .join(" · ")}
          mark={<TaskFileCover file={file} />}
          onClick={() => {
            view.open({ kind: "file", id: file.id });
          }}
        />
      ))}
    </RecordList>
  );
}

export function FilesPanel({ view }: { view: TaskPanelContext }) {
  const t = useTranslations();
  const { scene } = view;
  const requested = scene.files.filter(({ group }) => group === "review");
  const supporting = scene.files.filter(({ group }) => group === "support");
  const links = scene.files.filter(({ group }) => group === "links");
  return (
    <PanelFrame
      view={view}
      title={t("web.outlines.menu.latestFiles")}
      context={scene.title}
    >
      {!scene.files.length && (
        <p>
          {isStopped(scene)
            ? t("web.outlines.task.noFilesAdded")
            : t.rich("web.outlines.files.appearHere", {
                agent: scene.agent,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
        </p>
      )}
      {requested.length > 0 && <FileRows files={requested} view={view} />}
      {supporting.length > 0 && (
        <details className={css.disclosure}>
          <summary>
            {t("web.outlines.files.supporting", { count: supporting.length })}
          </summary>
          <FileRows files={supporting} view={view} />
        </details>
      )}
      {links.length > 0 && (
        <section className={css.group}>
          <h3>{t("web.outlines.files.links")}</h3>
          <FileRows files={links} view={view} />
        </section>
      )}
    </PanelFrame>
  );
}

export function resolveFileLinks(
  file: TaskLiveFile,
  webBase: string,
  navigation: SceneNavigation["navigation"],
  spaceId: string,
) {
  const paper = file.paper ?? file.document;
  const passage =
    file.place ??
    (paper?.pages[0]?.[0]?.kind === "title"
      ? paper.pages[0][1]?.id
      : undefined);
  // An uploaded file's page is its `href`; a paper is read here instead.
  const address = file.url ?? (paper ? undefined : file.href);
  const routes = ["file", "file_link", "goal_check_file"] as const;
  const scope = { spaceId };
  return {
    paper,
    passage,
    routeHref: allowedRouteHref(webBase, navigation, address, routes, scope),
    sourceHref: allowedSourceHref(webBase, navigation, address, routes, scope),
  };
}

export function FilePanel({
  view,
  file,
}: {
  view: TaskPanelContext;
  file: TaskLiveFile;
}) {
  const t = useTranslations();
  const format = useFormats();
  const download = file.url ? undefined : fileDownload(file);
  const { paper, passage, routeHref, sourceHref } = resolveFileLinks(
    file,
    view.webBase ?? "",
    view.navigation,
    view.spaceId,
  );
  const fileLabel = (
    <>
      {t.rich("web.outlines.files.openNamed", {
        title: file.title,
        v: (chunks) => <bdi>{chunks}</bdi>,
      })}{" "}
      <Icon icon={ArrowUpRight} />
    </>
  );
  return (
    <PanelFrame
      view={view}
      title={file.title}
      context={[fileKindName(t, file.kind), fileDetail(t, file)]
        .filter(Boolean)
        .join(" · ")}
      document
      actions={
        <div className={css.actions}>
          {view.scene.version && (
            <Button
              size="page-action"
              density="compact"
              onClick={() => {
                view.open({ kind: "result" });
              }}
            >
              {t("web.outlines.menu.viewResult")}
            </Button>
          )}
          <Button
            size="page-action"
            density="compact"
            onClick={() => {
              view.open({ kind: "files" });
            }}
          >
            {t("web.outlines.menu.latestFiles")}
          </Button>
        </div>
      }
    >
      <div className={css.fileLead}>
        <TaskFileCover file={file} />
        {file.summary && <p dir="auto">{file.summary}</p>}
      </div>
      <FileWarning file={file} />
      {file.versions.length > 0 && (
        <section className={css.group}>
          <h3>{t("web.outlines.files.versions")}</h3>
          <RecordList>
            {file.versions.map(({ version, chapter }) => (
              <RecordRow
                key={version}
                title={t(
                  file.draft && version === file.versions.at(-1)?.version
                    ? "web.outlines.task.versionDraft"
                    : "web.outlines.task.version",
                  { version: format.number(version) },
                )}
                line={
                  view.scene.chapters.find(({ id }) => id === chapter)?.title
                }
                onClick={() => {
                  view.openChapter(chapter);
                }}
              />
            ))}
          </RecordList>
        </section>
      )}
      {routeHref ? (
        <PageLink href={routeHref} navigate={view.onNavigate}>
          {fileLabel}
        </PageLink>
      ) : sourceHref ? (
        <Link href={sourceHref} target="_blank" rel="noopener noreferrer">
          {fileLabel}
        </Link>
      ) : file.preview === "scanning" ? (
        <p>{t("web.outlines.files.previewScanning")}</p>
      ) : file.preview === "none" ? (
        <p>{t("web.outlines.files.previewNone")}</p>
      ) : (
        paper && (
          <div className={css.paperFrame}>
            <Paper
              doc={paper}
              from={passage}
              phonePassage={view.phone}
              version={file.version}
            />
          </div>
        )
      )}
      {download && (
        <Button
          className={css.fileDownload}
          size="page-action"
          density="compact"
          data-phone={view.phone || undefined}
          leadingIcon={Download}
          onClick={download}
        >
          {t("web.outlines.menu.download")}
        </Button>
      )}
    </PanelFrame>
  );
}

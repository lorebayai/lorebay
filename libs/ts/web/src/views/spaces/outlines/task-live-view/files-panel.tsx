import { useTranslations } from "#translator";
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
  return [versionText(t, file), file.asOf && `as of ${file.asOf}`]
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
          line={[fileDetail(t, file), file.summary].filter(Boolean).join(" · ")}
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
  const { scene } = view;
  const requested = scene.files.filter(({ group }) => group === "review");
  const supporting = scene.files.filter(({ group }) => group === "support");
  const links = scene.files.filter(({ group }) => group === "links");
  return (
    <PanelFrame view={view} title="Latest files" context={scene.title}>
      {!scene.files.length && (
        <p>
          {isStopped(scene)
            ? "No files were added."
            : `Files will appear here as ${scene.agent} makes them.`}
        </p>
      )}
      {requested.length > 0 && <FileRows files={requested} view={view} />}
      {supporting.length > 0 && (
        <details className={css.disclosure}>
          <summary>
            {supporting.length} supporting{" "}
            {supporting.length === 1 ? "file" : "files"}
          </summary>
          <FileRows files={supporting} view={view} />
        </details>
      )}
      {links.length > 0 && (
        <section className={css.group}>
          <h3>Links</h3>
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
  const download = file.url ? undefined : fileDownload(file);
  const { paper, passage, routeHref, sourceHref } = resolveFileLinks(
    file,
    view.webBase ?? "",
    view.navigation,
    view.spaceId,
  );
  const fileLabel = (
    <>
      Open {file.title} <Icon icon={ArrowUpRight} />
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
              View result
            </Button>
          )}
          <Button
            size="page-action"
            density="compact"
            onClick={() => {
              view.open({ kind: "files" });
            }}
          >
            Latest files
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
          <h3>Versions</h3>
          <RecordList>
            {file.versions.map(({ version, chapter }) => (
              <RecordRow
                key={version}
                title={`Version ${String(version)}${file.draft && version === file.versions.at(-1)?.version ? " · Draft" : ""}`}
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
        <p>Preview is being checked.</p>
      ) : file.preview === "none" ? (
        <p>This file has no preview.</p>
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
          Download
        </Button>
      )}
    </PanelFrame>
  );
}

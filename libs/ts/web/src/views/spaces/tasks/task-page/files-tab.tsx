"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { FileDrop, FileUploadList } from "@lorebay/ui/file-upload";
import { FileListRow } from "@lorebay/ui/file-list-row";
import { ArrowUpRight, Download } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  AddFileDropArea,
  AddFileHeaderRow,
  UploadRowItems,
  emptyFilesLabel,
  isolate,
  justAddedLabel,
  type TaskFileAdding,
} from "./add-file";
import { fileDownload } from "./file-download";
import {
  fileMarkLabel,
  fileSummary,
  fileWarning,
  versionText,
  type FileRecord,
} from "./files-model";
import type { TaskStatus } from "../tasks-list/tasks-list-model";
import { FileCard } from "./file-card";
import { HostText } from "./host-text";

export { FileWarning } from "./file-card";
import css from "./files-tab.module.css";

function fileAction(t: Translate, file: FileRecord) {
  const url = file.url;
  if (url) {
    return {
      label: t("web.tasks.taskPage.openSource", { name: isolate(file.title) }),
      icon: ArrowUpRight,
      onSelect: () => {
        window.open(url, "_blank", "noopener,noreferrer");
      },
    };
  }
  const onSelect = fileDownload(file);
  return (
    onSelect && {
      label: t("web.tasks.taskPage.download", { name: isolate(file.title) }),
      icon: Download,
      onSelect,
    }
  );
}

function FileLine({
  file,
  justAdded,
  sceneStatus,
}: {
  file: FileRecord;
  justAdded: boolean;
  sceneStatus?: TaskStatus;
}) {
  const t = useTranslations();
  const sameAsScene =
    (file.mark === "Accepted" && sceneStatus === "accepted") ||
    (file.mark === "Returned" && sceneStatus === "returned");
  const summary = justAdded
    ? justAddedLabel(t)
    : (file.tombstone ??
      [
        file.preview === "none" ? t("web.tasks.taskPage.noPreview") : undefined,
        file.draft || file.live || (file.version ?? 0) > 1 || file.newerCopy
          ? versionText(t, file)
          : undefined,
        fileSummary(t, file),
      ]
        .filter(Boolean)
        .join(" · "));
  const warning = file.cantOpenNotice ?? fileWarning(t, file);
  return (
    <>
      {file.kind === "link" && file.host && <HostText host={file.host} />}
      {file.kind === "link" && file.host && summary && " · "}
      {summary}
      {warning && <span className={css.warning}>{warning}</span>}
      {!sameAsScene && file.mark && (
        <span className={css.fact}>{fileMarkLabel(t, file.mark)}</span>
      )}
      {file.newerCopy && (
        <a className={css.newer} href={file.newerCopy.href}>
          {t("web.tasks.taskPage.newerVersionLink", {
            version: file.newerCopy.number,
          })}
        </a>
      )}
    </>
  );
}

export interface FilesTabProps {
  active?: boolean;
  files: readonly FileRecord[];
  openFileId: string | null;
  hasResultDocument: (id: string) => boolean;
  onOpenFile: (id: string) => void;
  onOpenResult: (file: FileRecord) => void;
  onCloseFile: () => void;
  onNavigate?: (href: string) => void;
  phone: boolean;
  previewBackInHeader?: boolean;
  sceneStatus?: TaskStatus;
  adding?: TaskFileAdding;
  heading?: ReactNode;
}

export function FilesTab({
  active = true,
  files,
  openFileId,
  hasResultDocument,
  onOpenFile,
  onOpenResult,
  onCloseFile,
  onNavigate,
  phone,
  previewBackInHeader,
  sceneStatus,
  adding,
  heading,
}: FilesTabProps) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const listId = useId();
  const surface = useRef<HTMLDivElement>(null);
  const origin = useRef<string | null>(null);
  const file = active ? files.find(({ id }) => id === openFileId) : undefined;
  useLayoutEffect(() => {
    if (!active) return;
    if (file) {
      origin.current = file.id;
      return;
    }
    if (!origin.current) return;
    const row = surface.current?.querySelector<HTMLElement>(
      `[data-open-file="${CSS.escape(origin.current)}"]`,
    );
    if (!row) return;
    const frame = requestAnimationFrame(() => {
      row.focus({ preventScroll: true });
      origin.current = null;
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [active, file]);

  function inReader(candidate: FileRecord) {
    return candidate.group === "review" && hasResultDocument(candidate.id);
  }

  function inlineOpenable(candidate: FileRecord) {
    return Boolean(
      candidate.document ||
      candidate.asset ||
      candidate.preview ||
      candidate.tombstone ||
      candidate.url ||
      inReader(candidate),
    );
  }

  function openable(candidate: FileRecord) {
    return inlineOpenable(candidate) || Boolean(candidate.href);
  }

  function open(next: FileRecord) {
    if (inReader(next)) onOpenResult(next);
    else if (inlineOpenable(next)) onOpenFile(next.id);
    else if (next.href) onNavigate?.(next.href);
  }

  function shift(offset: number) {
    const openableFiles = files.filter(inlineOpenable);
    const current = openableFiles.findIndex(({ id }) => id === openFileId);
    const next = current >= 0 ? openableFiles[current + offset] : undefined;
    if (next) open(next);
  }

  const supporting = files.filter((candidate) => candidate.group === "support");
  const ordered = [
    ...files.filter((candidate) => candidate.group === "review"),
    ...(expanded ? supporting : supporting.slice(0, 5)),
    ...files.filter((candidate) => candidate.group === "links"),
  ];
  const hasRows = Boolean(files.length || adding?.rows.length);
  const choose = adding?.onChoose;

  function dismiss(key: string, row: HTMLElement) {
    const next = row.nextElementSibling as HTMLElement | null;
    const previous = row.previousElementSibling as HTMLElement | null;
    adding?.onDismiss(key);
    requestAnimationFrame(() => {
      const area = surface.current;
      const add = (
        area?.closest('[role="dialog"]') ?? area
      )?.querySelector<HTMLElement>("[data-add-file]");
      const target = next?.isConnected ? next : (add ?? previous);
      (
        target?.querySelector<HTMLElement>(
          'button:not([tabindex="-1"]), a[href]',
        ) ?? target
      )?.focus();
    });
  }

  return (
    <div
      className={css.filesTab}
      ref={surface}
      data-files-tab=""
      data-phone={phone || undefined}
    >
      {file && (
        <div className={css.preview}>
          <FileCard
            file={file}
            phone={phone}
            showBack={!previewBackInHeader}
            onPrevious={() => {
              shift(-1);
            }}
            onNext={() => {
              shift(1);
            }}
            onClose={onCloseFile}
          />
        </div>
      )}
      <div
        hidden={Boolean(file)}
        className={phone && !hasRows ? css.emptyWrap : undefined}
      >
        <FileDrop
          disabled={!adding?.onDrop}
          fill={phone && !hasRows}
          onDrop={(dropped) => {
            adding?.onDrop?.(dropped);
          }}
        >
          {!phone && (
            <AddFileHeaderRow
              heading={heading}
              phone={false}
              onChoose={hasRows ? choose : undefined}
            />
          )}
          {hasRows ? (
            <FileUploadList
              phone={phone}
              id={listId}
              aria-label={t("web.tasks.taskPage.filesTab")}
            >
              {adding && (
                <UploadRowItems
                  adding={adding}
                  phone={phone}
                  onDismiss={dismiss}
                />
              )}
              {ordered.map((file) => (
                <FileListRow
                  key={file.id}
                  variant="upload"
                  id={file.id}
                  title={file.title}
                  description={
                    <FileLine
                      file={file}
                      sceneStatus={sceneStatus}
                      justAdded={adding?.justAddedIds?.has(file.id) ?? false}
                    />
                  }
                  cover={{
                    kind: file.kind,
                    draft: file.draft,
                    preview: file.preview,
                    image: file.asset?.thumbnail ?? file.thumbnail,
                    monogram: file.sourceMark,
                  }}
                  thumbnail={file.thumbnailPreview}
                  phone={phone}
                  action={fileAction(t, file)}
                  onOpen={
                    openable(file)
                      ? () => {
                          origin.current = file.id;
                          open(file);
                        }
                      : undefined
                  }
                />
              ))}
            </FileUploadList>
          ) : !phone && choose ? (
            <AddFileDropArea onChoose={choose} />
          ) : phone ? (
            <p className={css.emptyPhone}>{emptyFilesLabel(t)}</p>
          ) : null}
          {supporting.length > 5 && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "lg"}
              className={css.more}
              aria-expanded={expanded}
              aria-controls={listId}
              onClick={() => {
                setExpanded(!expanded);
              }}
            >
              {expanded
                ? t("web.tasks.taskPage.showFewerSupportingFiles")
                : t("web.tasks.taskPage.showMoreSupportingFiles")}
            </Button>
          )}
        </FileDrop>
      </div>
    </div>
  );
}

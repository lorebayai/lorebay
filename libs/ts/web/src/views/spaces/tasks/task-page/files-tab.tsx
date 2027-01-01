"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { FileDrop } from "@lorebay/ui/file-upload";
import { FileListRow } from "@lorebay/ui/file-list-row";
import { formats } from "@lorebay/ui/format";
import { ArrowUpRight, ChevronDown, Download } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  AddFileButton,
  AddFileDropArea,
  AddFileHeaderRow,
  UploadRows,
  type TaskFileAdding,
} from "./add-file";
import { fileDownload } from "./file-download";
import {
  fileMarkLabel,
  fileMarkTone,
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
      label: t("web.tasks.taskPage.openSource"),
      icon: ArrowUpRight,
      onSelect: () => {
        window.open(url, "_blank", "noopener,noreferrer");
      },
    };
  }
  const onSelect = fileDownload(file);
  return (
    onSelect && {
      label: t("web.tasks.taskPage.download"),
      icon: Download,
      onSelect,
    }
  );
}

const groupIds = ["review", "support", "links"] as const;
type FileGroupId = (typeof groupIds)[number];

function fileLine(
  t: Translate,
  locale: string,
  file: FileRecord,
  groupVersion: number | undefined,
) {
  if (file.tombstone) return file.tombstone;
  return [
    file.preview === "none" ? t("web.tasks.taskPage.noPreview") : undefined,
    file.draft || (file.version !== undefined && file.version !== groupVersion)
      ? versionText(t, file)
      : undefined,
    file.size === undefined ? undefined : formats(locale).size(file.size),
    fileSummary(t, file),
  ]
    .filter(Boolean)
    .join(" · ");
}

function Group({
  groupId,
  files,
  phone,
  sceneStatus,
  openable,
  onOpen,
  onChoose,
}: {
  groupId: FileGroupId;
  files: readonly FileRecord[];
  phone: boolean;
  sceneStatus?: TaskStatus;
  openable: (file: FileRecord) => boolean;
  onOpen: (file: FileRecord) => void;
  onChoose?: () => void;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const [expanded, setExpanded] = useState(false);
  const listId = useId();
  if (!files.length && !onChoose) return null;
  const firstVersion = files[0]?.version;
  // Other groups' files stand outside the result, and their shared version would read as its.
  const groupVersion =
    groupId === "review" &&
    files.every(({ version }) => version === firstVersion)
      ? firstVersion
      : undefined;
  const fold = groupId === "support";
  const visible = fold && !expanded ? files.slice(0, 5) : files;
  const canExpand = fold && files.length > 5;
  const waitingOrReview =
    sceneStatus === "to review" || sceneStatus === "waiting";
  const label =
    groupId === "review" && !waitingOrReview
      ? t("web.tasks.taskPage.fileGroupRequested")
      : t("web.tasks.taskPage.fileGroup", { group: groupId });
  return (
    <section className={css.group} aria-label={label} data-group={groupId}>
      <div className={css.headingRow}>
        <h2 className={css.heading}>
          <span>{label}</span>
          <span className={css.count}>
            {formats(locale).number(files.length)}
          </span>
          {groupVersion !== undefined && !onChoose && (
            <span className={css.headingVersion}>
              {t("web.tasks.taskPage.versionLabel", { version: groupVersion })}
            </span>
          )}
        </h2>
        {onChoose && (
          <div className={css.headingActions}>
            {groupVersion !== undefined && (
              <span className={css.headingVersion}>
                {t("web.tasks.taskPage.versionLabel", {
                  version: groupVersion,
                })}
              </span>
            )}
            <AddFileButton phone={phone} onChoose={onChoose} />
          </div>
        )}
      </div>
      {files.length > 0 && (
        <ul className={css.items} id={listId} data-size="small">
          {visible.map((file) => {
            const warning = fileWarning(t, file);
            const sameAsScene =
              file.mark !== undefined &&
              ((file.mark === "Accepted" && sceneStatus === "accepted") ||
                (file.mark === "Returned" && sceneStatus === "returned"));
            return (
              <FileListRow
                key={file.id}
                id={file.id}
                title={file.title}
                description={
                  <>
                    {file.kind === "link" ? (
                      <span className={css.linkLine}>
                        {file.host && <HostText host={file.host} />}
                        {file.host &&
                          fileLine(t, locale, file, groupVersion) &&
                          " · "}
                        {fileLine(t, locale, file, groupVersion)}
                      </span>
                    ) : (
                      fileLine(t, locale, file, groupVersion)
                    )}
                    {file.cantOpenNotice && (
                      <span className={css.cantOpenDetail}>
                        {file.cantOpenNotice}
                      </span>
                    )}
                  </>
                }
                cover={{
                  kind: file.kind,
                  draft: file.draft,
                  preview: file.preview,
                  image: file.asset?.thumbnail ?? file.thumbnail,
                  monogram: file.sourceMark,
                }}
                thumbnail={file.thumbnailPreview}
                mark={
                  file.cantOpenNotice
                    ? t("web.tasks.taskPage.cantOpenLabel")
                    : (warning ??
                      (sameAsScene || !file.mark
                        ? undefined
                        : fileMarkLabel(t, file.mark)))
                }
                markTone={
                  file.cantOpenNotice || warning || sameAsScene
                    ? undefined
                    : fileMarkTone(file.mark)
                }
                warning={Boolean(file.cantOpenNotice || warning)}
                phone={phone}
                action={fileAction(t, file)}
                secondaryLink={
                  file.newerCopy && {
                    label: t("web.tasks.taskPage.newerVersionLink", {
                      version: file.newerCopy.number,
                    }),
                    href: file.newerCopy.href,
                  }
                }
                onOpen={
                  openable(file)
                    ? () => {
                        onOpen(file);
                      }
                    : undefined
                }
              />
            );
          })}
        </ul>
      )}
      {canExpand && (
        <Button
          variant="ghost"
          trailingIcon={ChevronDown}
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
            : t("web.tasks.taskPage.showMoreSupportingFiles", {
                count: files.length - visible.length,
              })}
        </Button>
      )}
    </section>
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
  sceneStatus?: TaskStatus;
  adding?: TaskFileAdding;
  heading?: ReactNode;
  emptyBox?: boolean;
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
  sceneStatus,
  adding,
  heading,
  emptyBox = true,
}: FilesTabProps) {
  const t = useTranslations();
  const surface = useRef<HTMLDivElement>(null);
  const origin = useRef<string | null>(null);
  const file = active ? files.find(({ id }) => id === openFileId) : undefined;
  useLayoutEffect(() => {
    if (!active || file || !origin.current) return;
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

  const buttonInGroup =
    Boolean(adding?.onChoose) && !heading && files.length > 0;

  return (
    <div
      className={css.filesTab}
      ref={surface}
      data-files-tab=""
      data-phone={phone || undefined}
    >
      {file && (
        <FileCard
          file={file}
          phone={phone}
          onPrevious={() => {
            shift(-1);
          }}
          onNext={() => {
            shift(1);
          }}
          onClose={() => {
            origin.current ??= file.id;
            onCloseFile();
          }}
        />
      )}
      <div hidden={Boolean(file)}>
        <FileDrop
          disabled={!adding?.onDrop}
          onDrop={(dropped) => {
            adding?.onDrop?.(dropped);
          }}
        >
          {!buttonInGroup && (
            <AddFileHeaderRow
              heading={heading}
              phone={phone}
              onChoose={adding?.onChoose}
            />
          )}
          {adding && <UploadRows adding={adding} phone={phone} />}
          {!files.length ? (
            adding?.rows.length ? null : adding?.onChoose &&
              !phone &&
              emptyBox ? (
              <AddFileDropArea onChoose={adding.onChoose} />
            ) : adding?.onChoose ? null : (
              <p className={css.empty}>{t("web.tasks.taskPage.filesEmpty")}</p>
            )
          ) : (
            <div className={css.list}>
              {groupIds.map((groupId) => (
                <Group
                  key={groupId}
                  groupId={groupId}
                  files={files.filter(
                    (candidate) => candidate.group === groupId,
                  )}
                  phone={phone}
                  sceneStatus={sceneStatus}
                  openable={openable}
                  onChoose={
                    buttonInGroup && groupId === "support"
                      ? adding?.onChoose
                      : undefined
                  }
                  onOpen={(next) => {
                    origin.current = next.id;
                    open(next);
                  }}
                />
              ))}
            </div>
          )}
        </FileDrop>
      </div>
    </div>
  );
}

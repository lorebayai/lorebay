"use client";

import { Button } from "@lorebay/ui/button";
import { FileListRow, FileStatus } from "@lorebay/ui/file-list-row";
import { FilePreview } from "@lorebay/ui/file-preview";
import { ArrowUpRight, ChevronDown, Download } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { fileDownload } from "./file-download";
import {
  fileKindName,
  fileWarning,
  sizeText,
  versionText,
  type FileRecord,
} from "./files-model";
import { HostText } from "./host-text";
import css from "./files-tab.module.css";

function fileAction(file: FileRecord) {
  const url = file.url;
  if (url) {
    return {
      label: "Open source",
      icon: ArrowUpRight,
      onSelect: () => {
        window.open(url, "_blank", "noopener,noreferrer");
      },
    };
  }
  const onSelect = fileDownload(file);
  return onSelect && { label: "Download", icon: Download, onSelect };
}

const groups = [
  { id: "review", label: "For review", settledLabel: "Requested" },
  { id: "support", label: "Supporting" },
  { id: "links", label: "Links" },
] as const;

export function FileWarning({ file }: { file?: FileRecord }) {
  if (!file) return null;
  const warning = fileWarning(file);
  if (!warning) return null;
  return file.hiddenRun ? (
    <details>
      <summary>
        <FileStatus warning>{warning}</FileStatus>
      </summary>
      <p>
        <q>{file.hiddenRun.words}</q>
      </p>
    </details>
  ) : (
    <FileStatus warning>{warning}</FileStatus>
  );
}

function deletedText(version: number | undefined) {
  return version === undefined
    ? "File deleted"
    : `File v${String(version)} deleted`;
}

function fileLine(file: FileRecord, groupVersion: number | undefined) {
  return [
    file.preview === "none" ? "No preview" : undefined,
    file.draft || (file.version !== undefined && file.version !== groupVersion)
      ? versionText(file)
      : undefined,
    file.size === undefined ? undefined : sizeText(file.size),
    file.summary,
  ]
    .filter(Boolean)
    .join(" · ");
}

function Group({
  group,
  files,
  phone,
  version,
  sceneWord,
  openable,
  onOpen,
}: {
  group: (typeof groups)[number];
  files: readonly FileRecord[];
  phone: boolean;
  version?: number;
  sceneWord: string;
  openable: (file: FileRecord) => boolean;
  onOpen: (file: FileRecord) => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const listId = useId();
  if (!files.length) return null;
  const groupVersion = group.id === "review" ? version : undefined;
  const fold = group.id === "support";
  const visible = fold && !expanded ? files.slice(0, 5) : files;
  const canExpand = fold && files.length > 5;
  const label =
    group.id === "review" &&
    sceneWord !== "To review" &&
    !sceneWord.startsWith("Waiting")
      ? group.settledLabel
      : group.label;
  return (
    <section className={css.group} aria-label={label} data-group={group.id}>
      <h2 className={css.heading}>
        <span>{label}</span>
        <span className={css.count}>{files.length}</span>
        {groupVersion !== undefined && (
          <span className={css.headingVersion}>Version {groupVersion}</span>
        )}
      </h2>
      <ul className={css.items} id={listId} data-size="small">
        {visible.map((file) => (
          <FileListRow
            key={file.id}
            id={file.id}
            title={file.title}
            description={
              file.kind === "link" ? (
                <span className={css.linkLine}>
                  {file.host && <HostText host={file.host} />}
                  {file.host && fileLine(file, groupVersion) && " · "}
                  {fileLine(file, groupVersion)}
                </span>
              ) : (
                fileLine(file, groupVersion)
              )
            }
            cover={{
              kind: file.kind,
              draft: file.draft,
              preview: file.preview,
              image: file.asset?.thumbnail ?? file.thumbnail,
              monogram: file.sourceMark,
            }}
            mark={
              fileWarning(file) ??
              (file.mark === sceneWord ? undefined : file.mark)
            }
            warning={Boolean(fileWarning(file))}
            phone={phone}
            action={fileAction(file)}
            secondaryLink={
              file.newerCopy && {
                label: `v${String(file.newerCopy.number)} is newer`,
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
        ))}
      </ul>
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
            ? "Show fewer supporting files"
            : `Show ${String(files.length - visible.length)} more supporting files`}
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
  version?: number;
  sceneWord: string;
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
  version,
  sceneWord,
}: FilesTabProps) {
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

  return (
    <div
      className={css.filesTab}
      ref={surface}
      data-files-tab=""
      data-phone={phone || undefined}
    >
      {file && (
        <FilePreview
          presentation="task"
          id={file.id}
          title={file.title}
          metadata={
            <>
              {[fileKindName(file.kind), versionText(file), file.filename]
                .filter(Boolean)
                .join(" · ")}
              {file.host && (
                <>
                  {" · "}
                  <HostText host={file.host} />
                </>
              )}
            </>
          }
          summary={file.summary}
          notice={
            <>
              {file.mark && <FileStatus>{file.mark}</FileStatus>}
              <FileWarning file={file} />
            </>
          }
          sourceHref={file.url}
          media={
            file.asset && (file.kind === "image" || file.kind === "video")
              ? { kind: file.kind, ...file.asset }
              : undefined
          }
          document={file.document}
          version={file.version}
          unavailable={
            file.tombstone
              ? deletedText(file.version ?? version)
              : file.preview === "scanning"
                ? "Preparing preview"
                : file.preview === "none"
                  ? "No preview for this archive."
                  : undefined
          }
          onDownload={fileDownload(file)}
          onPrevious={() => {
            shift(-1);
          }}
          onNext={() => {
            shift(1);
          }}
          phone={phone}
          onClose={() => {
            origin.current ??= file.id;
            onCloseFile();
          }}
        />
      )}
      <div hidden={Boolean(file)}>
        {!files.length ? (
          <p className={css.empty}>
            The agent’s files and links for this task appear here.
          </p>
        ) : (
          <div className={css.list}>
            {groups.map((group) => (
              <Group
                key={group.id}
                group={group}
                files={files.filter(
                  (candidate) => candidate.group === group.id,
                )}
                phone={phone}
                version={version}
                sceneWord={sceneWord}
                openable={openable}
                onOpen={(next) => {
                  origin.current = next.id;
                  open(next);
                }}
              />
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

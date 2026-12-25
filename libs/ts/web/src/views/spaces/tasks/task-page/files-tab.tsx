"use client";

import { useLocale, useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import { FileListRow } from "@lorebay/ui/file-list-row";
import { formats } from "@lorebay/ui/format";
import { ArrowUpRight, ChevronDown, Download } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { fileDownload } from "./file-download";
import {
  fileMarkTone,
  fileWarning,
  versionText,
  type FileRecord,
} from "./files-model";
import { FileCard } from "./file-card";
import { HostText } from "./host-text";

export { FileWarning } from "./file-card";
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

function fileLine(
  t: Translate,
  locale: string,
  file: FileRecord,
  groupVersion: number | undefined,
) {
  return [
    file.preview === "none" ? "No preview" : undefined,
    file.draft || (file.version !== undefined && file.version !== groupVersion)
      ? versionText(t, file)
      : undefined,
    file.size === undefined ? undefined : formats(locale).size(file.size),
    file.summary,
  ]
    .filter(Boolean)
    .join(" · ");
}

function Group({
  group,
  files,
  phone,
  sceneWord,
  openable,
  onOpen,
}: {
  group: (typeof groups)[number];
  files: readonly FileRecord[];
  phone: boolean;
  sceneWord: string;
  openable: (file: FileRecord) => boolean;
  onOpen: (file: FileRecord) => void;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const [expanded, setExpanded] = useState(false);
  const listId = useId();
  if (!files.length) return null;
  const firstVersion = files[0]?.version;
  const groupVersion = files.every(({ version }) => version === firstVersion)
    ? firstVersion
    : undefined;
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
                  {file.host &&
                    fileLine(t, locale, file, groupVersion) &&
                    " · "}
                  {fileLine(t, locale, file, groupVersion)}
                </span>
              ) : (
                fileLine(t, locale, file, groupVersion)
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
            markTone={
              fileWarning(file) || file.mark === sceneWord
                ? undefined
                : fileMarkTone(file.mark)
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

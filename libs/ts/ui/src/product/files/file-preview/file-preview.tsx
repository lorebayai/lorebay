"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import {
  ArrowDown,
  ArrowUp,
  Bot,
  ChevronLeft,
  Download,
  Eye,
  EyeOff,
  Link,
  type LucideIcon,
} from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import {
  MarkdownView,
  type MarkdownEntryLink,
} from "../../../patterns/markdown-view";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { ScanNotice } from "../../knowledge/scan-notice";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { personInitials } from "../../shared/person-initials";
import { StatusLabel } from "../../shared/status-label";
import { Figures } from "../file-thumbnail/figures";
import {
  DocumentPreview,
  type DocumentPreviewCopy,
  type FilePreviewPage,
} from "./document-preview";
import { ImagePreview, type ImagePreviewLabels } from "./image-preview";
import styles from "./file-preview.module.css";
import {
  TaskFilePreview,
  type TaskFilePreviewProps,
} from "./task-file-preview";
import { LtrValue } from "../../../primitives/ltr-value";

export type FilePreviewSource =
  | {
      kind: "agent";
      agent: Pick<
        AgentMarkProps,
        "name" | "harness" | "tone" | "letter" | "provenance"
      >;
      recipient: string;
      task: { key: string; title: string };
      age: string;
    }
  | { kind: "person"; name: string; initial?: string; age: string };

export type FilePreviewContent =
  | {
      kind: "pdf";
      pages: readonly [FilePreviewPage, ...FilePreviewPage[]];
      initialPage?: number;
    }
  | { kind: "image"; image: ReactNode; scanReason?: string }
  | {
      kind: "csv";
      columns: readonly { key: string; label: string; numeric?: boolean }[];
      rows: readonly {
        id: string;
        cells: Readonly<Record<string, ReactNode>>;
      }[];
      totalRows: number;
      review?: { resultVersion: string; taskKey: string };
    }
  | {
      kind: "markdown";
      markdown: string;
      entries?: Readonly<Record<string, MarkdownEntryLink>>;
    }
  | { kind: "preparing" }
  | {
      kind: "unavailable";
      extension: string;
      icon: LucideIcon;
      reason: string;
      scanReason?: string;
    };

export type FilePreviewCopy = DocumentPreviewCopy &
  ImagePreviewLabels & {
    attachedBy: string;
    madeBy: string;
    /** The agent's recipient, such as "for Priya". */
    madeFor: (recipient: string) => string;
    stored: string;
    /** The PDF's page count on a phone, such as "14 pages". */
    pageCount: (count: number) => string;
    /** The back link's label, naming where it goes, such as "Files". */
    back: string;
    openTask: (taskKey: string) => string;
    /** The table's region name, such as "pricing-sheet.csv, rows 1 to 200". */
    tableLabel: (name: string, rows: number) => string;
    /** The caption under a cut-off table, such as "Rows 1–200 of 1,240 · Download has every row". */
    rowsShown: (rows: number, total: number) => string;
    /** The review's result version, such as "in result v1". */
    resultVersion: (version: string) => string;
    openReview: (taskKey: string) => string;
    markdownViewLabel: string;
    renderedLabel: string;
    sourceLabel: string;
    /** The rendered Markdown's region name, such as "Refund policy preview". */
    markdownLabel: (title: string) => string;
    preparingTitle: string;
    preparingDetail: string;
    hiddenTitle: string;
    /** What the PDF hides, such as "2 runs of white text on pages 9 and 41". */
    hiddenSummary: (runs: number, pages: readonly number[]) => string;
    showHidden: (summary: string) => string;
    hideHidden: string;
    hiddenForAgents: (runs: number) => string;
    hiddenInDownload: string;
    /** The announcement after showing hidden text, such as "Showing hidden text on page 9." */
    hiddenShown: (pages: readonly number[]) => string;
    hiddenHidden: string;
    download?: string;
    copyLink?: string;
    previousFile?: string;
    nextFile?: string;
  };

export type FilePreviewProps = Omit<
  PartProps<"article">,
  "children" | "content"
> & {
  file: {
    /** Stable file identity across renders, unique even when names and versions match. */
    id: string;
    title: string;
    name: string;
    kindLabel: string;
    version: string;
    size: string;
    /** Storage context such as page count, dimensions or “requested file.” */
    storedDetails?: ReactNode;
    source: FilePreviewSource;
  };
  content: FilePreviewContent;
  copy: FilePreviewCopy;
  /** Auto uses the available container width. Phone and pager also work in fixed screen compositions. */
  presentation?: "auto" | "frame" | "pager" | "phone";
  onBack?: () => void;
  onPreviousFile?: () => void;
  onNextFile?: () => void;
  onCopyLink?: () => void;
  onOpenTask?: () => void;
  onOpenReview?: () => void;
} & (
    | { embedded?: false; onDownload: () => void }
    | {
        /** Shows the file and its preview controls inside a surrounding decision. */
        embedded: true;
        onDownload?: () => void;
      }
  );

type File = FilePreviewProps["file"];

function Attribution({
  source,
  copy,
}: {
  source: FilePreviewSource;
  copy: FilePreviewCopy;
}) {
  if (source.kind === "person") {
    return (
      <div className={styles.metadata}>
        <span>{copy.attachedBy}</span>
        <Avatar size="xs" aria-hidden="true">
          <AvatarFallback>
            {(source.initial ?? personInitials(source.name)).toUpperCase()}
          </AvatarFallback>
        </Avatar>
        <strong>{source.name}</strong>
        <span>
          · <bdi>{source.age}</bdi>
        </span>
      </div>
    );
  }
  return (
    <div className={styles.metadata}>
      <span>{copy.madeBy}</span>
      <AgentMark {...source.agent} />
      <span>
        {copy.madeFor(source.recipient)}
        <span className={styles.attributionTask}>
          {" "}
          · <span className={styles.mono}>{source.task.key}</span>{" "}
          {source.task.title}
        </span>{" "}
        · <bdi>{source.age}</bdi>
      </span>
    </div>
  );
}

function FileHeader({
  file,
  copy,
  smallDetails,
  actions,
  children,
  embedded,
}: {
  file: File;
  copy: FilePreviewCopy;
  smallDetails?: ReactNode;
  actions?: ReactNode;
  children?: ReactNode;
  embedded?: boolean;
}) {
  if (embedded) {
    if (!actions && !children) return null;
    return (
      <div className={styles.embeddedControls}>
        {actions}
        {children}
      </div>
    );
  }

  return (
    <header className={styles.header}>
      <h2 className={styles.title} dir="auto">
        {file.title}
      </h2>
      <p className={styles.fileKind}>
        {file.kindLabel} · <LtrValue>{file.name}</LtrValue> ·{" "}
        <LtrValue className={styles.mono}>{file.version}</LtrValue>
      </p>
      {smallDetails && <p className={styles.compactDetails}>{smallDetails}</p>}
      <Attribution source={file.source} copy={copy} />
      <p className={cx(styles.metadata, styles.storage)}>
        <span>
          {copy.stored} ·{" "}
          <LtrValue>
            <Figures text={file.size} className={styles.figure} />
          </LtrValue>
          {file.storedDetails && <> · {file.storedDetails}</>}
        </span>
      </p>
      {actions && <div className={styles.headerActions}>{actions}</div>}
      {children}
    </header>
  );
}

function DownloadButton({
  label,
  onDownload,
}: {
  label?: string;
  onDownload?: () => void;
}) {
  const t = useTranslations();
  if (!onDownload) return null;
  return (
    <Button leadingIcon={Download} onClick={onDownload}>
      {label ?? t("ui.files.filePreview.download")}
    </Button>
  );
}

function CsvPreview({
  file,
  content,
  copy,
}: {
  file: File;
  content: Extract<FilePreviewContent, { kind: "csv" }>;
  copy: FilePreviewCopy;
}) {
  const { columns, rows, totalRows } = content;
  return (
    <>
      <div className={styles.frame}>
        <div
          className={cx(styles.view, styles.tableView)}
          tabIndex={0}
          role="region"
          aria-label={copy.tableLabel(file.name, rows.length)}
        >
          <table>
            <thead>
              <tr>
                <th scope="col">#</th>
                {columns.map((column) => (
                  <th
                    key={column.key}
                    scope="col"
                    className={column.numeric ? styles.numeric : undefined}
                  >
                    {column.label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((row, index) => (
                <tr key={row.id}>
                  <th scope="row">{index + 1}</th>
                  {columns.map((column) => (
                    <td
                      key={column.key}
                      className={column.numeric ? styles.numeric : undefined}
                    >
                      {row.cells[column.key]}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      {rows.length > 0 && rows.length < totalRows && (
        <p className={styles.caption}>
          {copy.rowsShown(rows.length, totalRows)}
        </p>
      )}
    </>
  );
}

function SinglePreview({
  file,
  content,
  copy,
  onOpenReview,
  onDownload,
  embedded,
}: {
  file: File;
  content: Exclude<FilePreviewContent, { kind: "pdf" }>;
  copy: FilePreviewCopy;
  onOpenReview?: () => void;
  onDownload?: () => void;
  embedded?: boolean;
}) {
  const [source, setSource] = useState(false);
  switch (content.kind) {
    case "image":
      return (
        <>
          <FileHeader file={file} copy={copy} embedded={embedded}>
            {content.scanReason ? (
              <ScanNotice variant="header" reason={content.scanReason} />
            ) : null}
          </FileHeader>
          <ImagePreview image={content.image} labels={copy} />
        </>
      );
    case "csv":
      return (
        <>
          <FileHeader
            file={file}
            copy={copy}
            embedded={embedded}
            actions={
              content.review && (
                <>
                  <StatusLabel object="review" state="to-review" />
                  <span className={styles.caption}>
                    {copy.resultVersion(content.review.resultVersion)}
                  </span>
                  {onOpenReview && (
                    <Button size="sm" variant="primary" onClick={onOpenReview}>
                      {copy.openReview(content.review.taskKey)}
                    </Button>
                  )}
                </>
              )
            }
          />
          <CsvPreview file={file} content={content} copy={copy} />
        </>
      );
    case "markdown":
      return (
        <>
          <FileHeader
            file={file}
            copy={copy}
            embedded={embedded}
            actions={
              !embedded && (
                <SegmentedControl
                  aria-label={copy.markdownViewLabel}
                  className={styles.markdownSwitch}
                  value={source ? "source" : "rendered"}
                  onValueChange={(value) => {
                    setSource(value === "source");
                  }}
                >
                  <SegmentedControlItem value="rendered">
                    {copy.renderedLabel}
                  </SegmentedControlItem>
                  <SegmentedControlItem value="source">
                    {copy.sourceLabel}
                  </SegmentedControlItem>
                </SegmentedControl>
              )
            }
          />
          <div className={styles.frame}>
            <div
              className={styles.view}
              tabIndex={0}
              role="region"
              aria-label={copy.markdownLabel(file.title)}
            >
              {source ? (
                <pre className={styles.markdownSource}>{content.markdown}</pre>
              ) : (
                <div className={styles.markdownPage}>
                  <MarkdownView
                    markdown={content.markdown}
                    entries={content.entries}
                  />
                </div>
              )}
            </div>
          </div>
        </>
      );
    case "preparing":
      return (
        <>
          <FileHeader file={file} copy={copy} embedded={embedded} />
          <div className={styles.frame}>
            <div className={cx(styles.view, styles.center)}>
              <div className={styles.preparing}>
                <div className={styles.skeleton} aria-hidden="true">
                  <span />
                  <span />
                  <span />
                  <span />
                  <span />
                </div>
                <p role="status">
                  <strong>{copy.preparingTitle}</strong> ·{" "}
                  {copy.preparingDetail}
                </p>
                <DownloadButton label={copy.download} onDownload={onDownload} />
              </div>
            </div>
          </div>
        </>
      );
    case "unavailable":
      return (
        <>
          <FileHeader file={file} copy={copy} embedded={embedded}>
            {content.scanReason ? (
              <ScanNotice variant="header" reason={content.scanReason} />
            ) : null}
          </FileHeader>
          <div className={styles.frame}>
            <div className={cx(styles.view, styles.center)}>
              <div className={styles.unavailable}>
                <span className={styles.unavailableGlyph} aria-hidden="true">
                  <Icon icon={content.icon} />
                </span>
                <strong>{content.extension}</strong>
                <p>
                  {file.kindLabel} ·{" "}
                  <Figures text={file.size} className={styles.figure} />
                </p>
                <p>{content.reason}</p>
                <DownloadButton label={copy.download} onDownload={onDownload} />
              </div>
            </div>
          </div>
        </>
      );
  }
}

function PdfPreview({
  file,
  content,
  copy,
  embedded,
}: {
  file: File;
  content: Extract<FilePreviewContent, { kind: "pdf" }>;
  copy: FilePreviewCopy;
  embedded?: boolean;
}) {
  const [page, setPage] = useState(
    Math.min(
      content.pages.length,
      Math.max(1, Math.trunc(content.initialPage ?? 1) || 1),
    ),
  );
  const [showHidden, setShowHidden] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const helpId = useId();
  const hiddenPages = content.pages.flatMap((data, index) =>
    data.blocks.some((block) => block.kind === "hidden") ? [index + 1] : [],
  );
  const runCount = content.pages.reduce(
    (count, data) =>
      count + data.blocks.filter((block) => block.kind === "hidden").length,
    0,
  );
  const runDescription = copy.hiddenSummary(runCount, hiddenPages);
  function toggleHidden() {
    setShowHidden(!showHidden);
    if (showHidden) {
      setAnnouncement(copy.hiddenHidden);
      return;
    }
    setPage(
      hiddenPages.find((hiddenPage) => hiddenPage >= page) ??
        hiddenPages[0] ??
        page,
    );
    setAnnouncement(copy.hiddenShown(hiddenPages));
  }

  return (
    <>
      <FileHeader
        file={file}
        copy={copy}
        embedded={embedded}
        smallDetails={
          <>
            {file.kindLabel} · <LtrValue>{file.size}</LtrValue> ·{" "}
            <bdi>{copy.pageCount(content.pages.length)}</bdi>
          </>
        }
        actions={
          runCount > 0 && (
            <Button
              size="sm"
              variant="ghost"
              className={styles.hiddenToggle}
              leadingIcon={showHidden ? EyeOff : Eye}
              aria-pressed={showHidden}
              aria-controls={helpId}
              onClick={toggleHidden}
            >
              {showHidden ? copy.hideHidden : copy.showHidden(runDescription)}
            </Button>
          )
        }
      >
        {runCount > 0 && (
          <div className={styles.hiddenHelp} id={helpId} hidden={!showHidden}>
            <p>
              <strong>{copy.hiddenTitle}</strong>
              <span>{runDescription}</span>
            </p>
            <p>
              <Icon icon={Bot} />
              <span>{copy.hiddenForAgents(runCount)}</span>
            </p>
            <p>
              <Icon icon={Download} />
              <span>{copy.hiddenInDownload}</span>
            </p>
          </div>
        )}
      </FileHeader>
      <DocumentPreview
        name={file.name}
        pages={content.pages}
        embedded={embedded}
        page={page}
        onPageChange={setPage}
        showHidden={showHidden}
        hiddenPages={hiddenPages}
        copy={copy}
      />
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}

function FilePreviewPane({
  file,
  content,
  copy,
  presentation,
  embedded,
  onBack,
  onPreviousFile,
  onNextFile,
  onDownload,
  onCopyLink,
  onOpenTask,
  onOpenReview,
}: Pick<
  FilePreviewProps,
  | "file"
  | "content"
  | "copy"
  | "presentation"
  | "embedded"
  | "onBack"
  | "onPreviousFile"
  | "onNextFile"
  | "onDownload"
  | "onCopyLink"
  | "onOpenTask"
  | "onOpenReview"
>) {
  const t = useTranslations();
  const task = file.source.kind === "agent" ? file.source.task : undefined;
  const download = copy.download ?? t("ui.files.filePreview.download");
  const copyLink = copy.copyLink ?? t("ui.files.filePreview.copyLink");
  const previousFile =
    copy.previousFile ?? t("ui.files.filePreview.previousFile");
  const nextFile = copy.nextFile ?? t("ui.files.filePreview.nextFile");
  return (
    <div className={styles.pane}>
      {!embedded && (
        <header className={styles.toolbar}>
          {onBack && (
            <Button
              className={styles.back}
              size="sm"
              leadingIcon={ChevronLeft}
              variant="ghost"
              onClick={onBack}
            >
              {copy.back}
            </Button>
          )}
          <span className={styles.phoneFilename}>{file.name}</span>
          <div className={styles.fileSteps}>
            <IconButton
              label={previousFile}
              icon={ArrowUp}
              disabled={!onPreviousFile}
              focusableWhenDisabled
              onClick={onPreviousFile}
            />
            <IconButton
              label={nextFile}
              icon={ArrowDown}
              disabled={!onNextFile}
              focusableWhenDisabled
              onClick={onNextFile}
            />
          </div>
          <div className={styles.toolbarActions}>
            <Button
              leadingIcon={Download}
              aria-label={download}
              onClick={onDownload}
            >
              <span className={styles.toolbarLabel}>{download}</span>
            </Button>
            {onCopyLink && (
              <Button
                leadingIcon={Link}
                aria-label={copyLink}
                onClick={onCopyLink}
              >
                <span className={styles.toolbarLabel}>{copyLink}</span>
              </Button>
            )}
          </div>
        </header>
      )}
      <div className={styles.body} key={file.id}>
        {content.kind === "pdf" ? (
          <PdfPreview
            key={file.version}
            file={file}
            content={content}
            copy={copy}
            embedded={embedded}
          />
        ) : (
          <SinglePreview
            key={`${file.version}:${content.kind}`}
            file={file}
            content={content}
            copy={copy}
            embedded={embedded}
            onDownload={onDownload}
            onOpenReview={onOpenReview}
          />
        )}
      </div>
      {!embedded && presentation !== "frame" && (
        <footer className={styles.dock}>
          {task && onOpenTask && (
            <Button size="touch" onClick={onOpenTask}>
              {copy.openTask(task.key)}
            </Button>
          )}
          <Button size="touch" leadingIcon={Download} onClick={onDownload}>
            {download}
          </Button>
        </footer>
      )}
    </div>
  );
}

function FrameFilePreview({
  file,
  content,
  copy,
  presentation = "auto",
  embedded,
  onBack,
  onPreviousFile,
  onNextFile,
  onDownload,
  onCopyLink,
  onOpenTask,
  onOpenReview,
  className,
  render,
  ...props
}: FilePreviewProps) {
  return renderElement(
    "article",
    mergeProps(
      {
        className: partClassName(styles.preview, className),
        "data-variant": presentation,
        "data-embedded": embedded || undefined,
        "aria-label": embedded ? file.title : undefined,
        "data-kind": content.kind,
        children: (
          <FilePreviewPane
            {...{
              file,
              content,
              copy,
              presentation,
              embedded,
              onBack,
              onPreviousFile,
              onNextFile,
              onDownload,
              onCopyLink,
              onOpenTask,
              onOpenReview,
            }}
          />
        ),
      },
      props,
    ),
    render,
  );
}

export function FilePreview(props: FilePreviewProps | TaskFilePreviewProps) {
  return props.presentation === "task" ? (
    <TaskFilePreview {...props} />
  ) : (
    <FrameFilePreview {...props} />
  );
}

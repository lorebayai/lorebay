"use client";

import { useTranslations } from "#translator";
import { ArrowLeft, ArrowUpRight, Download } from "lucide-react";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { Paper, type Doc } from "../../tasks/result-reader";
import styles from "./task-file-preview.module.css";

export interface TaskFilePreviewProps {
  presentation: "task";
  id: string;
  title: string;
  metadata: ReactNode;
  summary: string;
  notice?: ReactNode;
  sourceHref?: string;
  document?: Doc;
  version?: number;
  media?: {
    kind: "image" | "video";
    url: string;
    thumbnail?: string;
    alt?: string;
  };
  unavailable?: string;
  phone?: boolean;
  showBack?: boolean;
  /** Without it, the file sits where it is and there is nothing to go back to. */
  onClose?: () => void;
  onDownload?: () => void;
  onPrevious?: () => void;
  onNext?: () => void;
}

export function TaskFilePreview({
  id,
  title,
  metadata,
  summary,
  notice,
  sourceHref,
  document,
  version,
  media,
  unavailable,
  phone,
  showBack = true,
  onClose,
  onDownload,
  onPrevious,
  onNext,
}: TaskFilePreviewProps) {
  const t = useTranslations();
  const heading = useRef<HTMLHeadingElement>(null);
  const surface = useRef<HTMLElement>(null);
  const buttonSize = phone ? "touch" : "lg";
  const pages = document?.pages.map((page) =>
    page.filter(
      (block) =>
        !(block.kind === "title" && block.text === title) &&
        !(block.kind === "lead" && block.text === summary),
    ),
  );

  useLayoutEffect(() => {
    if (!onClose) return;
    heading.current?.focus({ preventScroll: true });
    if (phone) surface.current?.scrollIntoView({ block: "start" });
    else heading.current?.scrollIntoView({ block: "nearest" });
  }, [id, phone, onClose]);

  return (
    <section
      className={styles.file}
      ref={surface}
      aria-label={t("ui.files.taskFilePreview.regionLabel", {
        title: `\u2068${title}\u2069`,
      })}
      data-phone={phone || undefined}
      onKeyDown={(event) => {
        if (
          event.key === "Escape" &&
          !event.nativeEvent.isComposing &&
          onClose
        ) {
          event.stopPropagation();
          onClose();
        }
        if (event.target !== heading.current) return;
        const step =
          event.key === "ArrowDown"
            ? onNext
            : event.key === "ArrowUp"
              ? onPrevious
              : undefined;
        if (step) {
          event.preventDefault();
          step();
        }
      }}
    >
      {onClose && showBack && (
        <Button
          variant="ghost"
          size={buttonSize}
          leadingIcon={ArrowLeft}
          onClick={onClose}
        >
          {t("ui.files.taskFilePreview.allFiles")}
        </Button>
      )}
      <header className={styles.header}>
        <h2 ref={heading} tabIndex={-1}>
          {title}
        </h2>
        <p>{metadata}</p>
        {notice}
        {summary && <p dir="auto">{summary}</p>}
      </header>
      {unavailable ? (
        <p className={styles.unavailable}>{unavailable}</p>
      ) : media?.kind === "image" ? (
        <img
          className={styles.media}
          src={media.url}
          alt={media.alt ?? title}
        />
      ) : media?.kind === "video" ? (
        <video
          className={styles.media}
          src={media.url}
          poster={media.thumbnail}
          aria-label={title}
          controls
          playsInline
        />
      ) : document ? (
        <div className={styles.paper}>
          <Paper doc={{ ...document, pages: pages ?? [] }} version={version} />
        </div>
      ) : undefined}
      {sourceHref ? (
        <Link
          className={styles.source}
          href={sourceHref}
          target="_blank"
          rel="noreferrer"
        >
          {t("ui.files.taskFilePreview.openSource")}{" "}
          <Icon icon={ArrowUpRight} />
        </Link>
      ) : (
        onDownload && (
          <Button size={buttonSize} leadingIcon={Download} onClick={onDownload}>
            {t("ui.files.taskFilePreview.download")}
          </Button>
        )
      )}
    </section>
  );
}

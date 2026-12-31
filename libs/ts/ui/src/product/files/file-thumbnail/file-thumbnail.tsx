"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  type PartProps,
  renderElement,
} from "@ui-sdk/react/primitive";
import { Download, Play, Sheet, type LucideIcon } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { LtrValue } from "../../../primitives/ltr-value";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { FileCover, type FileCoverPreview } from "./cover";
import { Figures } from "./figures";
import styles from "./file-thumbnail.module.css";

type PagePreview = { kind: "pdf" } & (
  | {
      draw: "invoice";
      org: string;
      to: string;
      items: readonly (readonly [string, string])[];
      total: string;
    }
  | { draw: "doc"; title: string; sub: string }
  | { draw: "receipt"; no: string | number; amount: string }
);

type KindDetails = { icon: LucideIcon; extension: string; size: string };

export type FileThumbnailPreview =
  | { kind: "cover"; file: FileCoverPreview }
  | PagePreview
  | { kind: "md"; head: string; lines: readonly string[] }
  | {
      kind: "sheet";
      rows: number;
      cols: number;
      cells?: readonly (readonly string[])[];
    }
  | {
      kind: "code";
      lines: readonly (
        string | readonly [before: string, highlight: string, after: string]
      )[];
    }
  | ({ kind: "image" } & ({ src: string } | { initial: string }))
  | ({ kind: "svg" } & (
      { src: string } | { title: string; bars: readonly number[] }
    ))
  | {
      kind: "still";
      src: string;
      srcSet?: string;
      sizes?: string;
      video?: boolean;
      duration?: string;
      fallback: KindDetails;
      onRenew?: (
        signal: AbortSignal,
      ) => Promise<"renewed" | "refused" | "fault">;
    }
  | { kind: "link"; icon: LucideIcon; title: string; host: string }
  | { kind: "video"; duration: string; posterSrc?: string; glyph?: LucideIcon }
  | { kind: "audio"; icon: LucideIcon; duration: string }
  | { kind: "archive"; icon: LucideIcon; entries: number }
  | { kind: "preparing"; icon: LucideIcon }
  | ({ kind: "none"; label: string; reason: string } & KindDetails)
  | ({ kind: "kind" } & KindDetails);

export type FileThumbnailProps = Omit<PartProps<"span">, "children"> & {
  preview: FileThumbnailPreview;
  draft?: boolean;
  fit?: "wide";
  size?: "xs";
  onDownload?: () => void;
};

function Text({
  children,
  className,
}: {
  children: ReactNode;
  className?: string;
}) {
  return <span className={cx(styles.text, className)}>{children}</span>;
}

function Glyph({ icon }: { icon: LucideIcon }) {
  return (
    <span className={styles.glyph}>
      <Icon icon={icon} />
    </span>
  );
}

function Bars({ widths }: { widths: readonly number[] }) {
  return (
    <span className={styles.lines}>
      {widths.map((width, index) => (
        <span
          key={index}
          className={styles.bar}
          style={{ width: `${String(width)}%` }}
        />
      ))}
    </span>
  );
}

function Page({ preview }: { preview: PagePreview }) {
  const t = useTranslations();
  switch (preview.draw) {
    case "invoice":
      return (
        <span className={styles.page}>
          <span className={styles.band} />
          <span className={styles.letterhead}>
            <span className={styles.logo} />
            <Text className={styles.organization}>{preview.org}</Text>
            <Text className={styles.dim}>
              {t("ui.files.fileThumbnail.invoice")}
            </Text>
          </span>
          <Text className={styles.dim}>{preview.to}</Text>
          <span className={styles.items}>
            {preview.items.map(([name, amount], index) => (
              <span key={index} className={styles.lineItem}>
                <Text>{name}</Text>
                <Text className={styles.mono}>{amount}</Text>
              </span>
            ))}
          </span>
          <span className={styles.sum}>
            <Text>{t("ui.files.fileThumbnail.total")}</Text>
            <Text className={cx(styles.mono, styles.amount, styles.keep)}>
              {preview.total}
            </Text>
          </span>
        </span>
      );
    case "doc":
      return (
        <span className={styles.page}>
          <Text className={styles.heading}>{preview.title}</Text>
          <Text className={styles.dim}>{preview.sub}</Text>
          <Bars widths={[96, 90, 94, 58]} />
          <Bars widths={[92, 86, 70]} />
          <Bars widths={[94, 64]} />
        </span>
      );
    case "receipt":
      return (
        <span className={styles.page}>
          <span className={styles.band} />
          <Text className={styles.dim}>
            {t("ui.files.fileThumbnail.refundReceipt")}
          </Text>
          <Text className={styles.heading}>
            {t("ui.files.fileThumbnail.orderNumber", { number: preview.no })}
          </Text>
          <Bars widths={[84, 62]} />
          <span className={styles.sum}>
            <Text>{t("ui.files.fileThumbnail.refunded")}</Text>
            <Text className={cx(styles.mono, styles.amount, styles.keep)}>
              {preview.amount}
            </Text>
          </span>
        </span>
      );
  }
}

function KindFallback({ details }: { details: KindDetails }) {
  return (
    <span className={styles.kind}>
      <Glyph icon={details.icon} />
      <span className={styles.kindDetails}>
        {details.extension && (
          <Text className={cx(styles.extension, styles.keep)}>
            <LtrValue>{details.extension}</LtrValue>
          </Text>
        )}
        {details.size && (
          <Text className={cx(styles.size, styles.keep)}>
            <Figures text={details.size} className={styles.mono} />
          </Text>
        )}
      </span>
    </span>
  );
}

type StillPreview = Extract<FileThumbnailPreview, { kind: "still" }>;

function StillImageInner({ preview }: { preview: StillPreview }) {
  const [phase, setPhase] = useState<
    "loading" | "renewing" | "retrying" | "failed"
  >("loading");
  const [attempt, setAttempt] = useState(0);
  const controllerRef = useRef<AbortController | undefined>(undefined);

  useEffect(
    () => () => {
      controllerRef.current?.abort();
    },
    [],
  );

  function handleError() {
    if (phase === "retrying" || !preview.onRenew) {
      setPhase("failed");
      return;
    }
    controllerRef.current?.abort();
    const controller = new AbortController();
    controllerRef.current = controller;
    setPhase("renewing");
    void preview.onRenew(controller.signal).then(
      (outcome) => {
        if (controller.signal.aborted) return;
        if (outcome === "renewed") {
          setAttempt((value) => value + 1);
          setPhase("retrying");
        } else {
          setPhase("failed");
        }
      },
      () => {
        if (!controller.signal.aborted) setPhase("failed");
      },
    );
  }

  if (phase === "renewing" || phase === "failed") {
    return <KindFallback details={preview.fallback} />;
  }

  const image = (
    <img
      key={attempt}
      className={styles.image}
      src={preview.src}
      srcSet={preview.srcSet}
      sizes={preview.sizes}
      alt=""
      onError={handleError}
    />
  );

  if (preview.video || preview.duration) {
    return (
      <span className={styles.poster}>
        {image}
        {preview.video && (
          <span className={styles.play}>
            <Icon icon={Play} />
          </span>
        )}
        {preview.duration && (
          <span className={styles.duration}>
            <LtrValue>{preview.duration}</LtrValue>
          </span>
        )}
      </span>
    );
  }

  return image;
}

function StillImage({ preview }: { preview: StillPreview }) {
  return <StillImageInner key={preview.src} preview={preview} />;
}

function Video({
  duration,
  posterSrc,
  glyph,
}: {
  duration: string;
  posterSrc?: string;
  glyph?: LucideIcon;
}) {
  return (
    <span className={styles.poster}>
      {posterSrc ? (
        <img className={styles.image} src={posterSrc} alt="" />
      ) : glyph ? (
        <Glyph icon={glyph} />
      ) : (
        <span className={styles.screen}>
          <span className={styles.screenHeading} />
          <span className={styles.screenLine} />
          <span className={styles.screenShortLine} />
          <span className={styles.screenBox} />
          <span className={styles.screenBox} />
          <span className={styles.screenButton} />
        </span>
      )}
      {!glyph && (
        <span className={styles.play}>
          <Icon icon={Play} />
        </span>
      )}
      <span className={styles.duration}>
        <LtrValue>{duration}</LtrValue>
      </span>
    </span>
  );
}

function Preview({
  preview,
  wide,
  onDownload,
}: {
  preview: FileThumbnailPreview;
  wide: boolean;
  onDownload?: () => void;
}) {
  const t = useTranslations();
  switch (preview.kind) {
    case "cover":
      return <FileCover file={preview.file} wide={wide} />;
    case "pdf":
      return <Page preview={preview} />;
    case "md":
      return (
        <span className={styles.content}>
          <Text className={styles.markdownHeading}>
            <span className={styles.hash}># </span>
            {preview.head}
          </Text>
          {preview.lines.map((line, index) => (
            <Text key={index} className={styles.paragraph}>
              {line}
            </Text>
          ))}
        </span>
      );
    case "code":
      return (
        <span className={styles.content}>
          {preview.lines.map((line, index) => (
            <Text key={index} className={styles.code}>
              <span className={styles.lineNumber}>{index + 1}</span>
              {typeof line === "string" ? (
                line
              ) : (
                <>
                  {line[0]}
                  <span className={styles.highlight}>{line[1]}</span>
                  {line[2]}
                </>
              )}
            </Text>
          ))}
        </span>
      );
    case "sheet": {
      const sheetCount = t.rich("ui.files.fileThumbnail.sheetSize", {
        rows: preview.rows,
        cols: preview.cols,
        more: (chunks) => <span className={styles.more}>{chunks}</span>,
      });
      if (!preview.cells?.length) {
        return (
          <span className={styles.factTile} data-fact="sheet">
            <Glyph icon={Sheet} />
            <Text className={cx(styles.count, styles.keep)}>{sheetCount}</Text>
          </span>
        );
      }
      return (
        <span className={styles.content}>
          <span className={styles.grid}>
            {preview.cells.slice(0, 4).map((row, rowIndex) =>
              Array.from({ length: 5 }, (_, columnIndex) => {
                const cell = row[columnIndex] ?? "";
                return (
                  <span
                    key={`${String(rowIndex)}-${String(columnIndex)}`}
                    className={rowIndex === 0 ? styles.gridHeader : undefined}
                  >
                    <Text
                      className={/^[$\d]/.test(cell) ? styles.mono : undefined}
                    >
                      {cell}
                    </Text>
                  </span>
                );
              }),
            )}
          </span>
          <Text className={cx(styles.count, styles.keep)}>{sheetCount}</Text>
        </span>
      );
    }
    case "svg":
      return "src" in preview ? (
        <img className={styles.image} src={preview.src} alt="" />
      ) : (
        <span className={styles.content}>
          <Text className={styles.heading}>{preview.title}</Text>
          <span className={styles.chart}>
            {preview.bars.map((bar, index) => (
              <span
                key={index}
                style={{
                  height: `${String(Math.min(100, Math.max(2, bar)))}%`,
                }}
              />
            ))}
          </span>
        </span>
      );
    case "image":
      return "src" in preview ? (
        <img className={styles.image} src={preview.src} alt="" />
      ) : (
        <span className={styles.imageCenter}>
          <span className={styles.logoTile}>{preview.initial}</span>
        </span>
      );
    case "still":
      return <StillImage preview={preview} />;
    case "link":
      return (
        <span className={styles.link}>
          <Glyph icon={preview.icon} />
          <Text className={cx(styles.linkTitle, styles.keep)}>
            {preview.title}
          </Text>
          <Text className={styles.host}>{preview.host}</Text>
        </span>
      );
    case "video":
      return (
        <Video
          duration={preview.duration}
          posterSrc={preview.posterSrc}
          glyph={preview.glyph}
        />
      );
    case "audio":
      return (
        <span className={styles.factTile}>
          <Glyph icon={preview.icon} />
          <Text className={cx(styles.factValue, styles.mono, styles.keep)}>
            <LtrValue>{preview.duration}</LtrValue>
          </Text>
        </span>
      );
    case "archive":
      return (
        <span className={styles.factTile}>
          <Glyph icon={preview.icon} />
          <Text className={cx(styles.count, styles.keep)}>
            {t("ui.files.fileThumbnail.archiveEntries", {
              count: preview.entries,
            })}
          </Text>
        </span>
      );
    case "preparing":
      return (
        <span className={styles.preparing}>
          <Glyph icon={preview.icon} />
          <Bars widths={[72, 92, 56]} />
          <Text className={cx(styles.wait, styles.keep)}>
            {t("ui.files.fileThumbnail.preparingPreview")}
          </Text>
        </span>
      );
    case "none":
      return (
        <span className={styles.unavailable}>
          <Glyph icon={preview.icon} />
          {preview.extension && (
            <Text className={cx(styles.extension, styles.keep)}>
              <LtrValue>{preview.extension}</LtrValue>
            </Text>
          )}
          <Text className={cx(styles.size, styles.keep)}>
            {preview.label} ·{" "}
            <Figures text={preview.size} className={styles.mono} />
          </Text>
          <span className={styles.reason}>{preview.reason}</span>
          {onDownload && (
            <>
              <Button
                className={styles.action}
                size="sm"
                leadingIcon={Download}
                onClick={onDownload}
              >
                {t("ui.files.fileThumbnail.download")}
              </Button>
              <IconButton
                className={styles.compactDownload}
                icon={Download}
                label={t("ui.files.fileThumbnail.download")}
                onClick={onDownload}
              />
            </>
          )}
        </span>
      );
    case "kind":
      return <KindFallback details={preview} />;
  }
}

export function FileThumbnail({
  preview,
  className,
  draft = false,
  fit,
  size,
  onDownload,
  render,
  "aria-label": label,
  ...props
}: FileThumbnailProps) {
  const hasAction = preview.kind === "none" && Boolean(onDownload);
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(
          preview.kind === "cover" ? styles.coverFrame : styles.thumbnail,
          className,
        ),
        "data-variant": preview.kind,
        "data-fit": fit,
        "data-size": size,
        "data-draft": draft ? "" : undefined,
        role: hasAction ? undefined : label ? "img" : undefined,
        "aria-label": hasAction ? undefined : label,
        "aria-hidden": hasAction || label ? undefined : true,
        children: (
          <Preview
            preview={preview}
            wide={fit === "wide"}
            onDownload={onDownload}
          />
        ),
      },
      props,
    ),
    render,
  );
}

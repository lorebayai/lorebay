"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { ChevronRight, Download, Link2Off, Pin } from "lucide-react";
import { Fragment, useLayoutEffect, useRef, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { partClassName } from "../../../styles/part-class-name";
import { ScanNotice } from "../../knowledge/scan-notice";
import { ActorMark, type ActorIdentity } from "../../shared/actor-mark";
import { personFirstName } from "../../shared/person-initials";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import { FileThumbnail, type FileThumbnailPreview } from "../file-thumbnail";
import { Figures } from "../file-thumbnail/figures";
import styles from "./file-tile.module.css";

export type FileTileProps = Omit<PartProps<"a">, "children"> & {
  name: string;
  preview: FileThumbnailPreview;
  variant?: "tile" | "row";
  size?: string;
  age?: string;
  version?: string;
  kind?: ReactNode;
  author?: ActorIdentity;
  draft?: boolean;
  /** Draws the tile as plain content, for a file with nothing to open. */
  plain?: boolean;
  /** The file's verdict when it differs from its result's verdict. */
  verdict?: Exclude<StatusState<"review">, "delivered">;
  unscanned?: boolean;
  cantOpenNotice?: string;
  pinned?: { at: string; newer?: { version: string; href: string } };
  /** Wraps long names instead of clamping and middle-truncating them. */
  wrapName?: boolean;
  onDownload?: () => void;
};

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function wrappedName(name: string) {
  return name.split(/(?<=[./])/u).map((part, index) => (
    <Fragment key={index}>
      {index > 0 && <wbr />}
      {part}
    </Fragment>
  ));
}

function FileName({
  name,
  row,
  wrap,
}: {
  name: string;
  row: boolean;
  wrap: boolean;
}) {
  const visible = useRef<HTMLSpanElement>(null);

  useLayoutEffect(() => {
    const label = visible.current;
    if (!label || wrap) return;
    const dot = name.lastIndexOf(".");
    const extension = dot > 0 && name.length - dot <= 9 ? name.slice(dot) : "";
    const stem = Array.from(
      graphemeSegmenter.segment(extension ? name.slice(0, dot) : name),
      ({ segment }) => segment,
    );

    function fit(element: HTMLSpanElement) {
      if (element.clientWidth === 0) return;
      element.textContent = name;
      const overflows = () => element.scrollHeight > element.clientHeight + 1;
      if (!overflows()) return;

      const shortened = (length: number) =>
        `${stem.slice(0, length).join("").trimEnd()}…${extension}`;
      let low = 0;
      let high = stem.length;
      while (low < high) {
        const middle = Math.ceil((low + high) / 2);
        element.textContent = shortened(middle);
        if (overflows()) high = middle - 1;
        else low = middle;
      }
      element.textContent = shortened(low);
    }

    const update = () => {
      fit(label);
    };
    update();
    let frame = 0;
    // Fitting resizes the observed label, so it waits a frame to stay out of the observer's loop.
    const observer = new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(update);
    });
    observer.observe(label);
    const fonts = document.fonts;
    fonts.addEventListener("loadingdone", update);
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      fonts.removeEventListener("loadingdone", update);
    };
  }, [name, row, wrap]);

  return (
    <span className={styles.name} title={name}>
      <VisuallyHidden dir="auto">{name}</VisuallyHidden>
      <span
        key={wrap ? "wrap" : "clip"}
        dir="auto"
        aria-hidden="true"
        className={styles.visibleName}
        ref={visible}
      >
        {wrap ? wrappedName(name) : name}
      </span>
    </span>
  );
}

export function FileTile({
  name,
  preview,
  variant = "tile",
  size,
  age,
  version,
  kind,
  author,
  draft,
  plain,
  verdict,
  unscanned,
  cantOpenNotice,
  pinned,
  wrapName = false,
  onDownload,
  className,
  render,
  ...props
}: FileTileProps) {
  const t = useTranslations();
  const row = variant === "row";
  const preparing = preview.kind === "preparing";
  const status =
    draft || verdict ? (
      <span className={styles.status}>
        {draft && <StatusLabel object="file" state="draft" />}
        {verdict && <StatusLabel object="review" state={verdict} />}
      </span>
    ) : null;
  const scanNotice = unscanned && !preparing ? <ScanNotice /> : null;
  const cantOpen = cantOpenNotice ? (
    <span className={styles.cantOpen}>
      <Icon icon={Link2Off} />
      <span>{cantOpenNotice}</span>
    </span>
  ) : null;
  const summary = [
    pinned ? undefined : version,
    preparing ? undefined : size,
    age,
  ]
    .filter(Boolean)
    .join(" · ");
  const facts = [
    size,
    author?.kind === "person" ? personFirstName(author.name) : author?.name,
    age,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <div
      className={partClassName(styles.root, className)}
      data-variant={variant}
      data-wrap-name={wrapName || undefined}
    >
      {renderElement(
        plain ? "div" : "a",
        mergeProps(
          nativeFocusOriginProps,
          {
            className: styles.open,
            "data-plain": plain || undefined,
            children: (
              <>
                <FileThumbnail
                  draft={draft}
                  preview={preview}
                  size={row ? "xs" : undefined}
                  className={styles.preview}
                  aria-label={
                    preparing
                      ? t("ui.files.fileTile.preparingPreview")
                      : undefined
                  }
                />
                <span className={styles.caption}>
                  <FileName name={name} row={row} wrap={wrapName} />
                  {row ? (
                    <>
                      {(kind || facts) && (
                        <span className={styles.compact}>
                          {kind}
                          {kind && facts && " · "}
                          <Figures text={facts} className={styles.cue} />
                        </span>
                      )}
                      {status}
                      {scanNotice}
                      {cantOpen}
                    </>
                  ) : (
                    (status || summary) && (
                      <span className={styles.meta}>
                        {status}
                        {summary && (
                          <span>
                            <Figures text={summary} className={styles.cue} />
                          </span>
                        )}
                      </span>
                    )
                  )}
                </span>
                {row && (
                  <>
                    <span className={styles.column}>{kind}</span>
                    <span className={styles.column}>
                      {size && <Figures text={size} className={styles.cue} />}
                    </span>
                    <span className={styles.column}>
                      {author && (
                        <ActorMark actor={author} className={styles.author} />
                      )}
                    </span>
                    <span className={styles.column}>{age}</span>
                  </>
                )}
              </>
            ),
          },
          props,
        ),
        render,
      )}
      {pinned && (
        <div className={styles.pinned}>
          <Icon className={styles.pin} icon={Pin} />
          <span>
            {t.rich("ui.files.fileTile.pinnedTo", {
              place: pinned.at,
              cue: (chunks) => <span className={styles.cue}>{chunks}</span>,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
          {pinned.newer && (
            <Link className={styles.newer} href={pinned.newer.href}>
              {t.rich("ui.files.fileTile.newerVersion", {
                version: pinned.newer.version,
                cue: (chunks) => <span className={styles.cue}>{chunks}</span>,
              })}
              <Icon icon={ChevronRight} />
            </Link>
          )}
        </div>
      )}
      {!row && preview.kind === "none" && onDownload && (
        <Button
          className={styles.download}
          size="sm"
          type="button"
          leadingIcon={Download}
          onClick={onDownload}
          aria-label={t("ui.files.fileTile.downloadFile", {
            name: `\u2068${name}\u2069`,
          })}
        >
          {t("ui.files.fileTile.download")}
        </Button>
      )}
      {!row && scanNotice}
      {!row && cantOpen}
    </div>
  );
}

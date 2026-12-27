"use client";

import { useTranslations } from "#translator";
import {
  useEffect,
  useId,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import {
  WidgetFrame,
  type WidgetFrameProps,
} from "../../../patterns/widget-frame";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { cx } from "../../../styles/cx";
import { InlineOverflow } from "../../../styles/inline-overflow";
import { useOverflowProps } from "../../../styles/overflow";
import { FileThumbnail, type FileThumbnailPreview } from "../file-thumbnail";
import {
  FileListRow,
  FileStatus,
  type FileListRowProps,
  type FileStatusTone,
} from "../file-list-row/file-list-row";
import css from "./file-shelf.module.css";
import { LtrValue } from "../../../primitives/ltr-value";

export type FileShelfItem = {
  id: string;
  title: string;
  preview?: FileThumbnailPreview;
  author?: ReactNode;
  state?: string;
  stateTone?: FileStatusTone;
  note?: string;
  reviewAge?: string;
  href?: string;
  onOpen?: () => void;
  draft?: boolean;
  stack?: {
    behind: readonly FileThumbnailPreview[];
    more: number;
  };
};

export function FileShelf({
  title,
  items,
  variant,
}: {
  title: string;
  items: readonly FileShelfItem[];
  variant?: "deliveries" | "attachments" | "compact-results";
}) {
  const format = useFormats();
  const shelfId = useId();
  const scrolling = useOverflowProps("inline");
  const [shelf, setShelf] = useState<HTMLUListElement | null>(null);
  const [more, setMore] = useState(false);
  useEffect(() => {
    if (!shelf || (variant !== "deliveries" && variant !== "attachments"))
      return;
    const measure = () => {
      const remaining =
        shelf.scrollWidth - shelf.clientWidth - Math.abs(shelf.scrollLeft);
      setMore(remaining > 2);
    };
    const resize = new ResizeObserver(measure);
    resize.observe(shelf);
    shelf.addEventListener("scroll", measure, { passive: true });
    return () => {
      resize.disconnect();
      shelf.removeEventListener("scroll", measure);
    };
  }, [items.length, shelf, variant]);
  function moveAttachmentFocus(event: KeyboardEvent<HTMLUListElement>) {
    const links = Array.from(
      event.currentTarget.querySelectorAll<HTMLElement>(
        "[data-open-file-tile]",
      ),
    );
    const index = links.findIndex((link) => link === event.target);
    if (index < 0 || links.length < 2) return;
    const forward =
      getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
    const next = {
      Home: 0,
      End: links.length - 1,
      ArrowLeft: (index - forward + links.length) % links.length,
      ArrowRight: (index + forward + links.length) % links.length,
    }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    links[next]?.focus();
  }

  return (
    <ul
      className={css.shelf}
      data-variant={variant}
      data-more={more || undefined}
      data-short={
        items.length > 0 && items.length < 4 ? String(items.length) : undefined
      }
      aria-label={title}
      {...scrolling}
      ref={(element) => {
        scrolling.ref(element);
        setShelf(element);
      }}
      onKeyDown={moveAttachmentFocus}
    >
      {items.map(
        (
          {
            id,
            title,
            preview,
            author,
            state,
            stateTone,
            note,
            reviewAge,
            href,
            onOpen,
            draft,
            stack,
          },
          index,
        ) => {
          const words = `${shelfId}-${String(index)}`;
          const [middle, back] = stack?.behind ?? [];
          const cover =
            stack && preview ? (
              <span className={css.cover} data-stacked="">
                {back && (
                  <span
                    className={cx(css.stackLayer, css.stackBack)}
                    aria-hidden="true"
                  >
                    <FileThumbnail preview={back} fit="wide" />
                  </span>
                )}
                {middle && (
                  <span
                    className={cx(css.stackLayer, css.stackMiddle)}
                    aria-hidden="true"
                  >
                    <FileThumbnail preview={middle} fit="wide" />
                  </span>
                )}
                <FileThumbnail
                  className={css.stackTop}
                  preview={preview}
                  fit="wide"
                  draft={draft}
                />
                <span className={css.count}>
                  <LtrValue>+{format.number(stack.more)}</LtrValue>
                </span>
              </span>
            ) : preview ? (
              <span className={css.cover}>
                <FileThumbnail preview={preview} fit="wide" draft={draft} />
              </span>
            ) : null;
          const body = (
            <>
              {cover}
              <InlineOverflow as="span" className={css.title}>
                <strong>{title}</strong>
              </InlineOverflow>
              {(author || state || reviewAge) && (
                <span className={css.byline}>
                  {author}
                  {state && <FileStatus tone={stateTone}>{state}</FileStatus>}
                  {reviewAge && (
                    <small className={css.age}>
                      <bdi>{reviewAge}</bdi>
                    </small>
                  )}
                </span>
              )}
              {note && <small dir="auto">{note}</small>}
            </>
          );

          return (
            <li key={id} data-review={Boolean(reviewAge) || undefined}>
              {href || onOpen ? (
                <Card className={css.tile}>
                  {href ? (
                    <a
                      href={href}
                      className={css.open}
                      onClick={
                        onOpen &&
                        ((event) => {
                          if (
                            event.defaultPrevented ||
                            event.button !== 0 ||
                            event.altKey ||
                            event.ctrlKey ||
                            event.metaKey ||
                            event.shiftKey
                          )
                            return;
                          event.preventDefault();
                          onOpen();
                        })
                      }
                      aria-labelledby={words}
                      data-open-file-tile=""
                    />
                  ) : (
                    <button
                      type="button"
                      className={css.open}
                      onClick={onOpen}
                      aria-labelledby={words}
                      data-open-file-tile=""
                    />
                  )}
                  <div className={css.words} id={words}>
                    {body}
                  </div>
                </Card>
              ) : (
                <div className={css.sample}>{body}</div>
              )}
            </li>
          );
        },
      )}
    </ul>
  );
}

export type FileReviewQueueProps = Pick<WidgetFrameProps, "size" | "menu"> & {
  count?: number;
  summary?: string;
  cards: readonly FileShelfItem[];
  rows: readonly FileListRowProps[];
  onOpen?: () => void;
};

export function FileReviewQueue({
  count,
  summary,
  cards,
  rows,
  size = "M",
  menu,
  onOpen,
}: FileReviewQueueProps) {
  const t = useTranslations();
  const empty = !summary && !cards.length && !rows.length;
  return (
    <WidgetFrame
      title={
        size === "phone" && count !== undefined
          ? t("ui.files.fileReviewQueue.titleWithCount", { count })
          : t("ui.files.fileReviewQueue.title")
      }
      headingLevel={2}
      size={size}
      cardClassName={empty ? undefined : css.reviewQueue}
      menu={menu}
      headerActions={
        onOpen && (
          <Button
            variant="ghost"
            size="sm"
            onClick={onOpen}
            aria-label={t("ui.files.fileReviewQueue.seeAllLabel")}
          >
            {t("ui.files.fileReviewQueue.seeAll")}
          </Button>
        )
      }
    >
      {summary && <p className={css.queueSummary}>{summary}</p>}
      {empty && <p>{t("ui.files.fileReviewQueue.empty")}</p>}
      {size === "phone"
        ? rows.length > 0 && (
            <ul
              className={css.queueRows}
              aria-label={t("ui.files.fileReviewQueue.resultsLabel")}
            >
              {rows.map((row) => (
                <FileListRow
                  key={row.id}
                  {...row}
                  action={undefined}
                  secondaryLink={undefined}
                  phone
                />
              ))}
            </ul>
          )
        : cards.length > 0 && (
            <FileShelf
              title={t("ui.files.fileReviewQueue.resultsLabel")}
              items={cards}
            />
          )}
    </WidgetFrame>
  );
}

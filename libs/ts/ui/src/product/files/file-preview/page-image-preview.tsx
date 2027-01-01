"use client";

import { useTranslations } from "#translator";
import {
  Pagination,
  PaginationItem,
  PaginationLink,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@ui-sdk/react/pagination";
import { ChevronLeft, ChevronRight } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./plain-preview.module.css";

const swipeDistance = 40;

export function PageImagePreview({
  count,
  image,
}: {
  count: number;
  image: (page: number, strip: boolean, label: string) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const [page, setPage] = useState(1);
  const [showStrip, setShowStrip] = useState(false);
  const selected = Math.min(page, count);
  const stripId = useId();
  const strip = useRef<HTMLUListElement>(null);
  const start = useRef<{ x: number; y: number } | null>(null);
  const pageLabel = (page: number) =>
    t("ui.files.plainPreview.page", { page: format.number(page) });
  const position = t("ui.files.plainPreview.position", {
    page: format.number(selected),
    count: format.number(count),
  });
  const move = (next: number) => {
    setPage(Math.max(1, Math.min(count, next)));
  };

  useLayoutEffect(() => {
    const list = strip.current;
    const current = list?.querySelector('[aria-current="page"]');
    if (!list || !current) return;
    const box = list.getBoundingClientRect();
    const item = current.getBoundingClientRect();
    list.scrollBy({
      left:
        Math.min(0, item.left - box.left) + Math.max(0, item.right - box.right),
    });
  }, [selected, showStrip]);

  return (
    <Pagination
      className={styles.pageLayout}
      aria-label={t("ui.files.plainPreview.pages")}
      page={selected}
      pageCount={count}
      onPageChange={setPage}
    >
      <div
        className={styles.pageImage}
        onTouchStart={({ touches }) => {
          const point = touches.length === 1 ? touches[0] : undefined;
          start.current = point ? { x: point.clientX, y: point.clientY } : null;
        }}
        onTouchEnd={({ changedTouches, currentTarget }) => {
          const point = changedTouches[0];
          const prior = start.current;
          start.current = null;
          if (!point || !prior) return;
          const x = point.clientX - prior.x;
          if (
            Math.abs(x) <=
            Math.max(swipeDistance, Math.abs(point.clientY - prior.y))
          )
            return;
          const direction =
            getComputedStyle(currentTarget).direction === "rtl" ? -1 : 1;
          move(selected + (x < 0 ? direction : -direction));
        }}
        onTouchCancel={() => {
          start.current = null;
        }}
      >
        {image(selected, false, pageLabel(selected))}
      </div>
      <PaginationList className={styles.pageControls}>
        <PaginationItem className={styles.pageStep}>
          <PaginationPrevious
            render={
              <IconButton
                icon={ChevronLeft}
                label={t("ui.files.documentPreview.previousPage")}
              >
                <Icon icon={ChevronLeft} />
              </IconButton>
            }
          />
        </PaginationItem>
        <PaginationItem>
          <Button
            variant="ghost"
            aria-expanded={showStrip}
            aria-controls={stripId}
            onClick={() => {
              setShowStrip(!showStrip);
            }}
          >
            <output aria-live="polite">{position}</output>
            <VisuallyHidden>
              {t("ui.files.plainPreview.choosePage")}
            </VisuallyHidden>
          </Button>
        </PaginationItem>
        <PaginationItem className={styles.pageStep}>
          <PaginationNext
            render={
              <IconButton
                icon={ChevronRight}
                label={t("ui.files.documentPreview.nextPage")}
              >
                <Icon icon={ChevronRight} />
              </IconButton>
            }
          />
        </PaginationItem>
      </PaginationList>
      <PaginationList
        id={stripId}
        hidden={!showStrip}
        className={styles.strip}
        ref={strip}
        onKeyDown={(event) => {
          if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
            return;
          const direction =
            getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
          const offsets: Record<string, number> = {
            ArrowLeft: -direction,
            ArrowRight: direction,
            ArrowUp: -1,
            ArrowDown: 1,
            Home: 1 - selected,
            End: count - selected,
          };
          const offset = offsets[event.key];
          if (offset === undefined) return;
          event.preventDefault();
          event.stopPropagation();
          const next = Math.max(1, Math.min(count, selected + offset));
          move(next);
          event.currentTarget
            .querySelectorAll<HTMLElement>('[data-slot="pagination-link"]')
            [next - 1]?.focus({ preventScroll: true });
        }}
      >
        {showStrip &&
          Array.from({ length: count }, (_, index) => index + 1).map(
            (number) => (
              <PaginationItem key={number}>
                <PaginationLink
                  className={styles.stripButton}
                  aria-label={pageLabel(number)}
                  page={number}
                  tabIndex={number === selected ? 0 : -1}
                >
                  {image(number, true, "")}
                  {format.number(number)}
                </PaginationLink>
              </PaginationItem>
            ),
          )}
      </PaginationList>
    </Pagination>
  );
}

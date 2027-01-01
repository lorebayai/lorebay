import { useTranslations } from "#translator";
import {
  Pagination,
  PaginationItem,
  PaginationLink,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@ui-sdk/react/pagination";
import { ChevronLeft, ChevronRight, EyeOff } from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { IconButton } from "../../../primitives/icon-button";
import { cx } from "../../../styles/cx";
import styles from "./file-preview.module.css";

export type FilePreviewPage = {
  heading: string;
  organization?: string;
  blocks: readonly (
    | { id: string; kind: "text"; text: string }
    | { id: string; kind: "hidden"; text: string }
  )[];
};

export type DocumentPreviewCopy = {
  /** The pages' navigation name, such as "refund-terms.pdf pages". */
  pagesLabel: (name: string) => string;
  pageView: string;
  /** The pager's name, such as "refund-terms.pdf, arrow keys or swipe turn pages". */
  pagerLabel: (name: string) => string;
  /** A page's name, such as "Page 3 of 14". */
  pageLabel: (page: number, count: number) => string;
  /** The pager's position around its styled numerals, such as "Page 3 of 14". */
  pageOf: (page: ReactNode, count: ReactNode) => ReactNode;
  /** A page rail item's name, such as "Page 9, hidden text". */
  railPage: (page: number, hidden: boolean) => string;
  /** The tag over a shown hidden run, such as "Hidden in the file: white text on white". */
  hiddenTag: string;
  previousPage?: string;
  nextPage?: string;
};

const swipeDistance = 40;
const railColumns = 2;

function Page({
  data,
  page,
  count,
  showHidden,
  hidePageNumber,
  copy,
}: {
  data: FilePreviewPage;
  page: number;
  count: number;
  showHidden: boolean;
  hidePageNumber?: boolean;
  copy: DocumentPreviewCopy;
}) {
  const format = useFormats();
  return (
    <div
      className={styles.page}
      role="document"
      aria-label={copy.pageLabel(page, count)}
    >
      {data.organization && (
        <p className={styles.organization}>{data.organization}</p>
      )}
      <h3>{data.heading}</h3>
      {data.blocks.map((block) =>
        block.kind === "text" ? (
          <p key={block.id}>{block.text}</p>
        ) : (
          <p
            key={block.id}
            className={styles.hiddenRun}
            data-shown={showHidden || undefined}
          >
            {showHidden ? (
              <>
                <span className={styles.hiddenTag}>
                  <Icon icon={EyeOff} />
                  {copy.hiddenTag}
                </span>
                {block.text}
              </>
            ) : (
              <span aria-hidden="true">{block.text}</span>
            )}
          </p>
        ),
      )}
      {!hidePageNumber && (
        <p className={styles.pageNumber}>{format.number(page)}</p>
      )}
    </div>
  );
}

function PageRail({
  count,
  page,
  markers,
  railPage,
}: {
  count: number;
  page: number;
  markers: readonly number[];
  railPage: DocumentPreviewCopy["railPage"];
}) {
  const format = useFormats();
  const rail = useRef<HTMLUListElement>(null);
  const [edges, setEdges] = useState({ before: false, after: false });

  function measureEdges(list: HTMLUListElement) {
    const before = list.scrollTop > 2;
    const after = list.scrollHeight - list.clientHeight - list.scrollTop > 2;
    setEdges((previous) =>
      previous.before === before && previous.after === after
        ? previous
        : { before, after },
    );
  }

  useLayoutEffect(() => {
    const list = rail.current;
    if (!list) return;

    function revealCurrent(element: HTMLUListElement) {
      const current = element.querySelector<HTMLElement>(
        '[aria-current="page"]',
      );
      if (!current || !element.clientHeight) return;
      const viewport = element.getBoundingClientRect();
      const bounds = current.getBoundingClientRect();
      const gutter = Number.parseFloat(
        getComputedStyle(element).paddingBlockStart,
      );
      if (bounds.top < viewport.top + gutter) {
        element.scrollTop += bounds.top - viewport.top - gutter;
      } else if (bounds.bottom > viewport.bottom - gutter) {
        element.scrollTop += bounds.bottom - viewport.bottom + gutter;
      }
      measureEdges(element);
    }

    revealCurrent(list);
    const observer = new ResizeObserver(() => {
      revealCurrent(list);
    });
    observer.observe(list);
    return () => {
      observer.disconnect();
    };
  }, [count, page]);

  return (
    <PaginationList
      ref={rail}
      className={styles.rail}
      data-file-preview-rail=""
      data-before={edges.before || undefined}
      data-after={edges.after || undefined}
      onScroll={(event) => {
        measureEdges(event.currentTarget);
      }}
    >
      {Array.from({ length: count }, (_, index) => {
        const item = index + 1;
        const marked = markers.includes(item);
        return (
          <PaginationItem key={item}>
            <PaginationLink
              aria-label={railPage(item, marked)}
              page={item}
              tabIndex={item === page ? 0 : -1}
              className={styles.railButton}
            >
              <span className={styles.miniPage} aria-hidden="true">
                <span />
                <span />
                <span />
                {marked && <span className={styles.miniRun} />}
                <span />
                <span />
              </span>
              {format.number(item)}
            </PaginationLink>
          </PaginationItem>
        );
      })}
    </PaginationList>
  );
}

function PagerControls({
  page,
  count,
  copy: { pageOf, previousPage, nextPage },
}: {
  page: number;
  count: number;
  copy: DocumentPreviewCopy;
}) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <PaginationList className={styles.turn}>
      <PaginationItem>
        <PaginationPrevious
          render={
            <IconButton
              icon={ChevronLeft}
              label={previousPage ?? t("ui.files.documentPreview.previousPage")}
            >
              <Icon className={styles.pagerChevron} icon={ChevronLeft} />
            </IconButton>
          }
        />
      </PaginationItem>
      <PaginationItem>
        <output aria-live="polite">
          {pageOf(
            <span>{format.number(page)}</span>,
            <span>{format.number(count)}</span>,
          )}
        </output>
      </PaginationItem>
      <PaginationItem>
        <PaginationNext
          render={
            <IconButton
              icon={ChevronRight}
              label={nextPage ?? t("ui.files.documentPreview.nextPage")}
            >
              <Icon className={styles.pagerChevron} icon={ChevronRight} />
            </IconButton>
          }
        />
      </PaginationItem>
    </PaginationList>
  );
}

export function DocumentPreview({
  name,
  pages,
  embedded,
  page,
  onPageChange,
  showHidden,
  hiddenPages,
  copy,
}: {
  name: string;
  pages: readonly [FilePreviewPage, ...FilePreviewPage[]];
  page: number;
  embedded?: boolean;
  onPageChange: (page: number) => void;
  showHidden: boolean;
  hiddenPages: readonly number[];
  copy: DocumentPreviewCopy;
}) {
  const t = useTranslations();
  const view = useRef<HTMLDivElement>(null);
  const gesture = useRef<{ id: number; x: number; y: number } | null>(null);
  const count = pages.length;
  const selected = Math.min(page, count);
  const data = pages[selected - 1] ?? pages[0];
  const singlePage = embedded && count === 1;

  useLayoutEffect(() => {
    if (view.current) view.current.scrollTop = 0;
  }, [selected]);

  function selectPage(next: number) {
    const target = Math.max(1, Math.min(count, next));
    onPageChange(target);
    return target;
  }

  function handleKeys(event: KeyboardEvent<HTMLElement>) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    const rail =
      event.target instanceof HTMLElement
        ? event.target.closest("[data-file-preview-rail]")
        : null;
    if (!rail && !event.currentTarget.hasAttribute("data-pager-focus")) return;
    const direction =
      getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
    const offsets: Record<string, number> = {
      ArrowLeft: -direction,
      ArrowRight: direction,
      Home: 1 - selected,
      End: count - selected,
    };
    if (rail) {
      offsets.ArrowUp = -railColumns;
      offsets.ArrowDown = railColumns;
    }
    const offset = offsets[event.key];
    if (offset === undefined) return;
    event.preventDefault();
    const target = selectPage(selected + offset);
    rail
      ?.querySelectorAll<HTMLElement>('[data-slot="pagination-link"]')
      [target - 1]?.focus({ preventScroll: true });
  }

  function startSwipe(event: PointerEvent<HTMLDivElement>) {
    if (!event.isPrimary || event.button !== 0) return;
    if (event.target instanceof Element && event.target.closest("button"))
      return;
    gesture.current = {
      id: event.pointerId,
      x: event.clientX,
      y: event.clientY,
    };
    event.currentTarget.setPointerCapture(event.pointerId);
  }

  function finishSwipe(event: PointerEvent<HTMLDivElement>) {
    const start = gesture.current;
    if (start?.id !== event.pointerId) return;
    gesture.current = null;
    const x = event.clientX - start.x;
    const y = event.clientY - start.y;
    if (Math.abs(x) <= Math.max(swipeDistance, Math.abs(y))) return;
    const direction =
      getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
    selectPage(selected + (x < 0 ? direction : -direction));
  }

  function cancelSwipe(event: PointerEvent<HTMLDivElement>) {
    if (gesture.current?.id === event.pointerId) gesture.current = null;
  }

  return (
    <Pagination
      aria-label={copy.pagesLabel(name)}
      className={styles.document}
      page={selected}
      pageCount={count}
      onPageChange={onPageChange}
      onKeyDown={handleKeys}
    >
      <div
        className={cx(
          styles.frame,
          singlePage ? styles.embeddedPage : styles.documentFrame,
        )}
      >
        <div
          className={cx(styles.view, styles.pageView)}
          ref={view}
          tabIndex={0}
          role="region"
          aria-label={copy.pageView}
        >
          <Page
            data={data}
            page={selected}
            count={count}
            showHidden={showHidden}
            hidePageNumber={singlePage}
            copy={copy}
          />
        </div>
        {!singlePage && (
          <PageRail
            page={selected}
            count={count}
            markers={showHidden ? hiddenPages : []}
            railPage={copy.railPage}
          />
        )}
      </div>
      {!singlePage && (
        <div
          className={styles.pager}
          tabIndex={0}
          role="group"
          aria-roledescription={t("ui.files.documentPreview.pagerRole")}
          aria-label={copy.pagerLabel(name)}
          data-pager-focus=""
          onKeyDown={handleKeys}
          onPointerDown={startSwipe}
          onPointerUp={finishSwipe}
          onPointerCancel={cancelSwipe}
          onLostPointerCapture={cancelSwipe}
        >
          <div className={styles.pagerPage}>
            <Page
              data={data}
              page={selected}
              count={count}
              showHidden={showHidden}
              copy={copy}
            />
          </div>
          <PagerControls page={selected} count={count} copy={copy} />
        </div>
      )}
    </Pagination>
  );
}

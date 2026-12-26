"use client";

import { useTranslations } from "#translator";
import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Button } from "../../../primitives/button";
import css from "./chapter-detail.module.css";

const rowsPerPage = 6;

export type DetailRow = { id: string; content: ReactNode };
export type DetailLane = { title: string; rows: readonly DetailRow[] };

function fittedLanes(lanes: readonly DetailLane[], start = 0, end = Infinity) {
  let index = 0;
  return lanes.flatMap(({ title, rows }) => {
    const cursor = index;
    index += rows.length;
    const visible = rows.slice(
      Math.max(0, start - cursor),
      Math.max(0, end - cursor),
    );
    return visible.length ? [{ title, rows: visible }] : [];
  });
}

function Lanes({
  lanes,
  shown,
  measure,
}: {
  lanes: readonly DetailLane[];
  shown: number;
  measure: React.Ref<HTMLDivElement>;
}) {
  return (
    <div className={css.lanes} ref={measure}>
      {lanes.map(({ title, rows }, at) => {
        const visible = lanes
          .slice(0, at)
          .reduce((remaining, lane) => remaining - lane.rows.length, shown);
        return (
          <section
            key={title}
            className={css.lane}
            data-detail-lane={visible > 0 ? title : undefined}
            data-unfitted={visible <= 0 || undefined}
            inert={visible <= 0 || undefined}
          >
            <h3>{title}</h3>
            <ul>
              {rows.map(({ id, content }, index) => (
                <li
                  key={id}
                  data-detail-row={index < visible ? id : undefined}
                  data-measure-row={id}
                  data-unfitted={index >= visible || undefined}
                  inert={index >= visible || undefined}
                >
                  {content}
                </li>
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}

export function DetailColumn({
  lanes,
  room,
  all,
  expanded,
  onCompactFit,
  compactStart,
}: {
  lanes: readonly DetailLane[];
  room: number;
  all: () => void;
  expanded?: string;
  onCompactFit?: (shown: number) => void;
  compactStart?: number;
}) {
  const t = useTranslations();
  const [starts, setStarts] = useState([0]);
  const [fitted, setFitted] = useState({
    start: -1,
    shown: 0,
    height: 0,
    canPage: false,
  });
  const measure = useRef<HTMLDivElement>(null);
  const paging = useRef<HTMLDivElement>(null);
  const footer = useRef<HTMLDivElement>(null);
  const focusPage = useRef(false);
  const start = compactStart ?? starts.at(-1) ?? 0;
  const total = lanes.reduce((sum, { rows }) => sum + rows.length, 0);
  const end = Math.min(start + rowsPerPage, total);
  const measured = useMemo(
    () => fittedLanes(lanes, start, end),
    [lanes, start, end],
  );
  const back = starts.length > 1;
  const shown = fitted.start === start ? fitted.shown : 0;
  const remaining = total - start - shown;
  const fit = useEffectEvent(() => {
    const probe = measure.current;
    if (!probe) return;
    const foot = footer.current;
    const footerHeight = foot
      ? foot.offsetHeight + parseFloat(getComputedStyle(foot).marginBlockStart)
      : 0;
    const rows = [...probe.querySelectorAll<HTMLElement>("[data-measure-row]")];
    const ends = rows.map((row) => row.offsetTop + row.offsetHeight);
    const fits = ends.findLastIndex((position, index) => {
      const needsFooter = !onCompactFit && (back || start + index + 1 < total);
      return position + (needsFooter ? footerHeight : 0) <= room - 2;
    });
    const opened = rows.findIndex((row) => row.dataset.measureRow === expanded);
    if (!onCompactFit && opened > 0 && opened > fits) {
      setStarts([...starts, start + opened]);
      return;
    }
    const last = rows[fits];
    const box = probe.getBoundingClientRect();
    const layoutWidth = parseFloat(getComputedStyle(probe).width);
    // Keep the fractional row edge for the pager, independent of camera scale.
    const height =
      last && box.width
        ? Number(
            (
              ((last.getBoundingClientRect().bottom - box.top) * layoutWidth) /
              box.width
            ).toFixed(3),
          )
        : 0;
    const canPage = footerHeight <= room - 2;
    setFitted((current) =>
      current.start === start &&
      current.shown === fits + 1 &&
      current.height === height &&
      current.canPage === canPage
        ? current
        : { start, shown: fits + 1, height, canPage },
    );
    onCompactFit?.(fits + 1);
  });
  useEffect(() => {
    const probe = measure.current;
    if (!probe) return;
    const observer = new ResizeObserver(() => {
      fit();
    });
    observer.observe(probe);
    if (footer.current) observer.observe(footer.current);
    return () => {
      observer.disconnect();
    };
  }, []);
  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      fit();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [back, measured, room, start, total, expanded, onCompactFit]);

  useEffect(() => {
    if (!focusPage.current || fitted.start !== start) return;
    const first = paging.current?.querySelector<HTMLElement>(
      "[data-detail-row] :is(button:not(:disabled), a[href], summary), [data-visible-footer] button",
    );
    if (first) {
      focusPage.current = false;
      first.focus({ preventScroll: true });
    }
  }, [fitted, start]);

  const move = (next: number[]) => {
    focusPage.current = true;
    setStarts(next);
  };
  const page = !onCompactFit && fitted.canPage && (remaining > 0 || back);

  return (
    <div className={css.column} ref={paging}>
      <div
        className={css.laneWindow}
        style={{ blockSize: shown ? fitted.height : 0 }}
      >
        <Lanes lanes={measured} shown={shown} measure={measure} />
      </div>
      {!onCompactFit && (
        <div
          className={css.pagination}
          ref={footer}
          data-visible-footer={page || undefined}
          data-unfitted={!page || undefined}
          inert={!page || undefined}
        >
          {back && (
            <Button
              className={css.pageButton}
              size="page-action"
              variant="ghost"
              onClick={() => {
                move(starts.slice(0, -1));
              }}
            >
              {t("ui.goalLive.detailColumn.back")}
            </Button>
          )}
          {(remaining > 0 || !back) && (
            <Button
              className={css.pageButton}
              size="page-action"
              variant="ghost"
              onClick={() => {
                if (shown) move([...starts, start + shown]);
                else all();
              }}
            >
              {t("ui.goalLive.detailColumn.more", {
                count: Math.max(1, remaining),
              })}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

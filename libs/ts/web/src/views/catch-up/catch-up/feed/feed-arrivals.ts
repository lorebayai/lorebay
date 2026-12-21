import {
  motionDuration,
  motionReduced,
  observeMotionReduction,
  scrollContainer,
} from "../../../../shell/list-motion";
import {
  createContext,
  useContext,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  type RefObject,
} from "react";

export const FeedArrivalContext = createContext<{
  pendingIds: ReadonlySet<string>;
  onRead: (ids: readonly string[]) => void;
} | null>(null);

type ReadingPosition = {
  rows: Map<HTMLElement, number>;
  held: ReadonlySet<string> | undefined;
  scroller: HTMLElement | null;
  scrollTop: number;
  anchor?: HTMLElement;
};

function cards(list: HTMLElement) {
  return [...list.querySelectorAll<HTMLElement>("[data-feed-card]")];
}

function observeReading(
  stream: HTMLElement,
  scroller: HTMLElement,
  arrivals: readonly HTMLElement[],
  motion: readonly Animation[],
  onRead: (ids: readonly string[]) => void,
) {
  const unread = new Set(arrivals);
  const coverage = new Map<HTMLElement, number>();
  const documentScroll = scroller === document.scrollingElement;
  const target = documentScroll ? document : scroller;
  let scrollTop = scroller.scrollTop;
  let settled = motion.length === 0;
  let stopped = false;

  function checkCoverage(down: boolean) {
    if (!settled || !document.hasFocus() || document.hidden) return;
    const viewport = scroller.getBoundingClientRect();
    const top = documentScroll ? 0 : Math.max(0, viewport.top);
    const bottom = documentScroll
      ? innerHeight
      : Math.min(innerHeight, viewport.bottom);
    const left = documentScroll ? 0 : Math.max(0, viewport.left);
    const right = documentScroll
      ? innerWidth
      : Math.min(innerWidth, viewport.right);
    const read: string[] = [];
    for (const row of unread) {
      if (!stream.contains(row)) {
        unread.delete(row);
        coverage.delete(row);
        continue;
      }
      const rect = row.getBoundingClientRect();
      if (
        !row.checkVisibility({
          visibilityProperty: true,
          opacityProperty: true,
        }) ||
        !rect.width ||
        !rect.height ||
        rect.bottom <= top ||
        rect.top >= bottom ||
        rect.right <= left ||
        rect.left >= right
      ) {
        coverage.delete(row);
        continue;
      }
      const visibleFrom = Math.max(0, top - rect.top);
      const visibleTo = Math.min(rect.height, bottom - rect.top);
      const covered = coverage.get(row) ?? 0;
      if (visibleFrom > covered + 1) {
        coverage.delete(row);
        continue;
      }
      coverage.set(row, Math.max(covered, visibleTo));
      if (down && visibleTo === rect.height && row.dataset.feedCard) {
        read.push(row.dataset.feedCard);
        unread.delete(row);
        coverage.delete(row);
      }
    }
    if (!unread.size) stop();
    if (read.length) onRead(read);
  }

  function resetCoverage() {
    coverage.clear();
    scrollTop = scroller.scrollTop;
  }

  function onFocus() {
    resetCoverage();
    checkCoverage(false);
  }

  function onScroll() {
    const next = scroller.scrollTop;
    if (next < scrollTop || !document.hasFocus()) coverage.clear();
    const down = next > scrollTop;
    scrollTop = next;
    checkCoverage(down);
  }

  function stop() {
    stopped = true;
    target.removeEventListener("scroll", onScroll);
    window.removeEventListener("blur", resetCoverage);
    window.removeEventListener("focus", onFocus);
    document.removeEventListener("visibilitychange", onFocus);
  }

  target.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("blur", resetCoverage);
  window.addEventListener("focus", onFocus);
  document.addEventListener("visibilitychange", onFocus);
  if (settled) checkCoverage(false);
  else
    void Promise.allSettled(motion.map((animation) => animation.finished)).then(
      () => {
        if (stopped) return;
        settled = true;
        onFocus();
      },
    );
  return stop;
}

export function useFeedReading(
  list: RefObject<HTMLDivElement | null>,
  signature: string | undefined,
  onRead: ((id: string) => void) | undefined,
) {
  const mark = useEffectEvent((ids: readonly string[]) => {
    for (const id of ids) onRead?.(id);
  });
  useLayoutEffect(() => {
    const stream = list.current;
    const scroller = stream && scrollContainer(stream);
    if (signature === undefined || !stream || !scroller) return;
    const unseen = cards(stream).filter((row) =>
      row.hasAttribute("data-unseen"),
    );
    if (!unseen.length) return;
    return observeReading(
      stream,
      scroller,
      unseen,
      unseen.flatMap((row) => row.getAnimations()),
      mark,
    );
  }, [list, signature]);
}

export function useFeedArrivals(pending: boolean) {
  const owner = useContext(FeedArrivalContext);
  const list = useRef<HTMLDivElement>(null);
  const reading = useRef<ReadingPosition | null>(null);
  const stopReading = useRef<(() => void) | null>(null);
  const stopMotion = useRef<(() => void) | null>(null);

  function show(event: React.MouseEvent, release: () => void) {
    const stream = list.current;
    if (stream) {
      const scroller = scrollContainer(stream);
      const scrollTop = scroller?.scrollTop ?? 0;
      const top =
        scroller === document.scrollingElement
          ? 0
          : (scroller?.getBoundingClientRect().top ?? 0);
      const rows = new Map<HTMLElement, number>();
      let anchor: HTMLElement | undefined;
      for (const row of cards(stream)) {
        const rect = row.getBoundingClientRect();
        if (!anchor && scrollTop > 0 && rect.bottom > top) anchor = row;
        rows.set(row, rect.top);
      }
      reading.current = {
        rows,
        held: owner?.pendingIds,
        scroller,
        scrollTop,
        anchor,
      };
      if (event.currentTarget === document.activeElement)
        stream.focus({ preventScroll: true });
    }
    release();
  }

  useLayoutEffect(() => {
    const stream = list.current;
    const before = reading.current;
    if (pending || !stream || !before) return;
    reading.current = null;

    const { anchor, rows, held, scroller, scrollTop } = before;
    const arrivals = cards(stream).filter(
      (row) =>
        !rows.has(row) && (!held || held.has(row.dataset.feedCard ?? "")),
    );
    if (!arrivals.length) return;
    if (scroller?.isConnected) {
      const previousTop = anchor && rows.get(anchor);
      if (anchor && previousTop !== undefined && stream.contains(anchor))
        scroller.scrollTop += anchor.getBoundingClientRect().top - previousTop;
      else scroller.scrollTop = scrollTop;
    }
    const readingScroller = scrollContainer(stream);

    const motion: Animation[] = [];
    if (!motionReduced()) {
      const style = getComputedStyle(stream);
      const duration = motionDuration(style, "--new-items-pill-fold-size");
      const easing = style.getPropertyValue("--easing-out").trim();
      const dayTops = new Map<HTMLElement, number>();
      const folds = arrivals.flatMap((row) => {
        const day = row.parentElement;
        if (!day) return [];
        const top = row.getBoundingClientRect().top;
        const start = dayTops.get(day) ?? top;
        dayTops.set(day, start);
        return [{ row, offset: start - top }];
      });
      const shifts = [...rows].flatMap(([row, previous]) => {
        if (!stream.contains(row)) return [];
        const offset = previous - row.getBoundingClientRect().top;
        return Math.abs(offset) >= 1 ? [{ row, offset }] : [];
      });
      if (duration) {
        for (const { row, offset } of folds) {
          motion.push(
            row.animate(
              [
                {
                  opacity: 0,
                  transform: `translateY(${String(offset)}px) scaleY(0)`,
                },
                { opacity: 1, transform: "none" },
              ],
              { duration, easing },
            ),
          );
        }
        for (const { row, offset } of shifts) {
          motion.push(
            row.animate(
              [
                { transform: `translateY(${String(offset)}px)` },
                { transform: "none" },
              ],
              { duration, easing },
            ),
          );
        }
      }
    }

    stopMotion.current?.();
    if (motion.length) {
      const cancel = () => {
        for (const animation of motion) animation.cancel();
      };
      const stopWatching = observeMotionReduction(cancel);
      stopMotion.current = () => {
        stopWatching();
        cancel();
      };
      void Promise.allSettled(
        motion.map((animation) => animation.finished),
      ).then(stopWatching);
    }
    if (!readingScroller || !owner) return;
    stopReading.current?.();
    stopReading.current = observeReading(
      stream,
      readingScroller,
      arrivals,
      motion,
      owner.onRead,
    );
  });

  useLayoutEffect(
    () => () => {
      stopReading.current?.();
      stopMotion.current?.();
    },
    [],
  );

  return { list, show };
}

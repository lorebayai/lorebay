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
  moving: Map<HTMLElement, Animation>,
  onRead: (ids: readonly string[]) => void,
) {
  const submitted = new Set<HTMLElement>();
  const coverage = new Map<HTMLElement, number>();
  const documentScroll = scroller === document.scrollingElement;
  const target = documentScroll ? document : scroller;
  let scrollTop = scroller.scrollTop;

  function checkCoverage(down: boolean) {
    if (!document.hasFocus() || document.hidden) return;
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
    for (const row of cards(stream)) {
      if (moving.has(row)) {
        coverage.delete(row);
        continue;
      }
      if (!row.hasAttribute("data-unseen") || submitted.has(row)) continue;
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
        submitted.add(row);
        coverage.delete(row);
      }
    }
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

  const observer = new MutationObserver((changes) => {
    for (const change of changes) {
      if (
        change.target instanceof HTMLElement &&
        change.type === "attributes"
      ) {
        submitted.delete(change.target);
        coverage.delete(change.target);
      }
    }
    for (const row of [...coverage.keys(), ...submitted]) {
      if (stream.contains(row)) continue;
      coverage.delete(row);
      submitted.delete(row);
    }
    checkCoverage(false);
  });
  observer.observe(stream, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ["data-unseen", "data-reading-version"],
  });

  function onMotion(event: Event) {
    if (event.target instanceof HTMLElement) coverage.delete(event.target);
    if (event.type === "feed-settled") checkCoverage(false);
  }

  function stop() {
    stream.removeEventListener("feed-moving", onMotion);
    stream.removeEventListener("feed-settled", onMotion);
    observer.disconnect();
    target.removeEventListener("scroll", onScroll);
    window.removeEventListener("blur", resetCoverage);
    window.removeEventListener("focus", onFocus);
    document.removeEventListener("visibilitychange", onFocus);
  }

  stream.addEventListener("feed-moving", onMotion);
  stream.addEventListener("feed-settled", onMotion);
  target.addEventListener("scroll", onScroll, { passive: true });
  window.addEventListener("blur", resetCoverage);
  window.addEventListener("focus", onFocus);
  document.addEventListener("visibilitychange", onFocus);
  checkCoverage(false);
  return stop;
}

export function useFeedArrivals(
  pending: boolean,
  enabled: boolean,
  phone: boolean,
  onRead: ((id: string) => void) | undefined,
) {
  const owner = useContext(FeedArrivalContext);
  const list = useRef<HTMLDivElement>(null);
  const reading = useRef<ReadingPosition | null>(null);
  const revealed = useRef<ReadonlySet<string>>(undefined);
  const moving = useRef(new Map<HTMLElement, Animation>());
  const stopMotion = useRef<(() => void) | null>(null);
  const mark = useEffectEvent((ids: readonly string[]) => {
    for (const id of ids) {
      if (owner && revealed.current?.has(id)) owner.onRead([id]);
      else onRead?.(id);
    }
  });

  useLayoutEffect(() => {
    const stream = list.current;
    const scroller = stream && scrollContainer(stream);
    if (!enabled || !stream || !scroller) return;
    return observeReading(stream, scroller, moving.current, mark);
  }, [enabled, phone]);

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
    revealed.current = held;
    if (scroller?.isConnected) {
      const previousTop = anchor && rows.get(anchor);
      if (anchor && previousTop !== undefined && stream.contains(anchor))
        scroller.scrollTop += anchor.getBoundingClientRect().top - previousTop;
      else scroller.scrollTop = scrollTop;
    }
    stopMotion.current?.();
    const blocked = moving.current;
    const motion: Animation[] = [];
    function animate(
      row: HTMLElement,
      frames: Keyframe[],
      timing: KeyframeAnimationOptions,
    ) {
      const animation = row.animate(frames, timing);
      blocked.set(row, animation);
      motion.push(animation);
      row.dispatchEvent(new Event("feed-moving", { bubbles: true }));
      const resume = () => {
        if (blocked.get(row) !== animation) return;
        blocked.delete(row);
        // Rebase this row on its settled bounds without counting motion as scroll.
        row.dispatchEvent(new Event("feed-settled", { bubbles: true }));
      };
      void animation.finished.then(resume, resume);
    }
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
          animate(
            row,
            [
              {
                opacity: 0,
                transform: `translateY(${String(offset)}px) scaleY(0)`,
              },
              { opacity: 1, transform: "none" },
            ],
            { duration, easing },
          );
        }
        for (const { row, offset } of shifts) {
          animate(
            row,
            [
              { transform: `translateY(${String(offset)}px)` },
              { transform: "none" },
            ],
            { duration, easing },
          );
        }
      }
    }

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
  });

  useLayoutEffect(
    () => () => {
      stopMotion.current?.();
    },
    [],
  );

  return { list, show };
}

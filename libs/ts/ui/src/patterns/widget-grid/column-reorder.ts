import { useTranslations } from "#translator";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
} from "react";
import { useFormats } from "../../format";
import { moveWidget } from "./layout";
import { motionAllowed } from "./reorder";

type Lift = { id: string; index: number; mode: "keyboard" | "pointer" };
type PointerMove = {
  id: string;
  pointerId: number;
  startX: number;
  startY: number;
  x: number;
  y: number;
  slot: HTMLElement;
  surface: HTMLElement;
  capture: HTMLElement;
  shiftX: number;
  shiftY: number;
  frame: number;
};

function sharesRow(a: DOMRect, b: DOMRect) {
  return (
    Math.abs(a.top - b.top) < 12 && (a.right <= b.left || b.right <= a.left)
  );
}

function scrollSurface(element: HTMLElement) {
  for (
    let parent = element.parentElement;
    parent;
    parent = parent.parentElement
  ) {
    if (
      /(auto|scroll)/.test(getComputedStyle(parent).overflowY) &&
      parent.scrollHeight > parent.clientHeight
    )
      return parent;
  }
  return window;
}

export function useColumnWidgetReorder<T extends { id: string; kind: string }>({
  items,
  update: setItems,
  title,
  say,
  projectColumns,
  saveRef,
}: {
  items: readonly T[];
  update: (items: T[]) => void;
  title: (kind: string, id: string) => string;
  say: (message: string) => void;
  projectColumns?: (items: readonly T[]) => readonly (readonly T[])[];
  saveRef?: RefObject<HTMLElement | null>;
}) {
  const t = useTranslations();
  const { number } = useFormats();
  const root = useRef<HTMLDivElement>(null);
  const line = useRef<HTMLSpanElement>(null);
  const [lift, setLift] = useState<Lift | null>(null);
  const draft = useRef<Lift | null>(null);
  const pointer = useRef<PointerMove | null>(null);
  const focusNext = useRef<string | null>(null);
  const release = useRef<Map<string, DOMRect> | null>(null);
  const settlements = useRef(new WeakMap<HTMLElement, Animation>());

  function slot(id: string) {
    return root.current?.querySelector<HTMLElement>(
      `[data-column-item="${CSS.escape(id)}"]`,
    );
  }

  function surfaces() {
    return Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-column-item]") ?? [],
    ).flatMap((element) => {
      const id = element.dataset.columnItem;
      const surface = element.querySelector<HTMLElement>(
        "[data-column-surface]",
      );
      return id !== undefined && surface ? [{ id, surface }] : [];
    });
  }

  function settle(positions: ReadonlyMap<string, DOMRect>) {
    const allowed = motionAllowed();
    const moved = surfaces().flatMap(({ id, surface }) => {
      const before = positions.get(id);
      if (!before) return [];
      settlements.current.get(surface)?.cancel();
      if (!allowed) return [];
      const after = surface.getBoundingClientRect();
      const x = before.x - after.x;
      const y = before.y - after.y;
      return Math.abs(x) > 0.5 || Math.abs(y) > 0.5 ? [{ surface, x, y }] : [];
    });
    for (const { surface, x, y } of moved) {
      const style = getComputedStyle(surface);
      const token = style.getPropertyValue("--widget-grid-motion-size").trim();
      const duration =
        Number.parseFloat(token) * (token.endsWith("ms") ? 1 : 1000);
      settlements.current.set(
        surface,
        surface.animate(
          [
            { transform: `translate(${String(x)}px, ${String(y)}px)` },
            { transform: "none" },
          ],
          {
            duration: duration || 200,
            easing: style.getPropertyValue("--easing-out").trim() || "ease-out",
          },
        ),
      );
    }
  }

  function candidates(id: string) {
    const rendered = new Map(
      Array.from(
        root.current?.querySelectorAll<HTMLElement>("[data-column-item]") ?? [],
        (element) => [element.dataset.columnItem, element],
      ),
    );
    return items
      .filter((item) => item.id !== id)
      .flatMap((item, index) => {
        const element = rendered.get(item.id);
        return element
          ? [{ element, index, rect: element.getBoundingClientRect() }]
          : [];
      });
  }

  function changeLift(next: Lift | null) {
    draft.current = next;
    setLift(next);
  }

  function mentionPosition(current: Lift) {
    const item = items.find(({ id }) => id === current.id);
    if (item)
      say(
        t("ui.widgetPatterns.widgetGrid.columnPosition", {
          widget: title(item.kind, item.id),
          position: number(current.index + 1, { useGrouping: false }),
          count: number(items.length, { useGrouping: false }),
        }),
      );
  }

  function finish(commit: boolean) {
    const current = draft.current;
    const moving = pointer.current;
    pointer.current = null;
    if (moving) {
      cancelAnimationFrame(moving.frame);
      if (moving.capture.hasPointerCapture(moving.pointerId))
        moving.capture.releasePointerCapture(moving.pointerId);
      if (current) {
        const widgets = surfaces();
        if (motionAllowed())
          release.current = new Map(
            widgets.map(({ id, surface }) => [
              id,
              surface.getBoundingClientRect(),
            ]),
          );
        else
          for (const { surface } of widgets)
            settlements.current.get(surface)?.cancel();
      }
      const caught = !current && moving.surface.style.transform;
      const before = caught
        ? moving.surface.getBoundingClientRect()
        : undefined;
      moving.surface.style.removeProperty("transform");
      if (before) settle(new Map([[moving.id, before]]));
    }
    if (!current) return;
    changeLift(null);
    const item = items.find(({ id }) => id === current.id);
    if (!item) return;
    if (!commit) {
      say(
        t("ui.widgetPatterns.widgetGrid.columnCanceled", {
          widget: title(item.kind, item.id),
        }),
      );
      return;
    }
    const index = items.indexOf(item);
    const next = moveWidget(items, index, current.index);
    if (items[current.index]?.id !== item.id) {
      if (current.mode === "keyboard") {
        focusNext.current = current.id;
        for (const { surface } of surfaces())
          settlements.current.get(surface)?.cancel();
      }
      setItems(next);
    }
    say(
      t("ui.widgetPatterns.widgetGrid.columnMovedTo", {
        widget: title(item.kind, item.id),
        position: number(current.index + 1, { useGrouping: false }),
        count: number(items.length, { useGrouping: false }),
      }),
    );
  }

  useLayoutEffect(() => {
    const target = focusNext.current;
    if (target !== null) {
      focusNext.current = null;
      // A lone widget's grip is disabled, so its next control takes the focus, else Save.
      const item = slot(target);
      const next =
        item?.querySelector<HTMLElement>("[data-column-grip]:not(:disabled)") ??
        item?.querySelector<HTMLElement>("button:not(:disabled)") ??
        saveRef?.current ??
        document.querySelector<HTMLElement>("[data-widget-save]");
      next?.focus({ preventScroll: true });
    }
    const positions = release.current;
    release.current = null;
    if (positions) settle(positions);
  });

  useLayoutEffect(() => {
    const marker = line.current;
    const board = root.current;
    if (!marker || !board || !lift) return;
    const showLine = () => {
      if (projectColumns) {
        const from = items.findIndex(({ id }) => id === lift.id);
        const projected = projectColumns(moveWidget(items, from, lift.index));
        const column = projected.findIndex((lane) =>
          lane.some(({ id }) => id === lift.id),
        );
        const lane = projected[column];
        const columnNode = board.querySelector<HTMLElement>(
          `[data-column-lane="${String(column)}"]`,
        );
        if (lane && columnNode) {
          const laneRect = columnNode.getBoundingClientRect();
          const bounds = board.getBoundingClientRect();
          const index = lane.findIndex(({ id }) => id === lift.id);
          const gap =
            Number.parseFloat(getComputedStyle(columnNode).rowGap) || 0;
          const preceding = lane.slice(0, index).reduce((height, item) => {
            return (
              height +
              (slot(item.id)?.getBoundingClientRect().height ?? 0) +
              gap
            );
          }, 0);
          marker.hidden = false;
          marker.dataset.axis = "block";
          marker.style.transform = `translate(${String(laneRect.left - bounds.left)}px, ${String(laneRect.top - bounds.top + preceding - 6)}px)`;
          marker.style.width = `${String(laneRect.width)}px`;
          marker.style.height = "3px";
          return;
        }
      }
      const remaining = candidates(lift.id);
      const before = remaining.find(({ index }) => index === lift.index);
      const after = remaining.find(({ index }) => index === lift.index - 1);
      const original = slot(lift.id)?.getBoundingClientRect();
      const target = before ?? after;
      if (!target) {
        marker.hidden = true;
        return;
      }
      const { rect } = target;
      const boardRect = board.getBoundingClientRect();
      const rtl = getComputedStyle(board).direction === "rtl";
      const roomAtEnd = rtl
        ? rect.left - boardRect.left
        : boardRect.right - rect.right;
      const vertical =
        before && after
          ? sharesRow(before.rect, after.rect)
          : Boolean(
              (before || (original && roomAtEnd >= original.width)) &&
              ((original && sharesRow(rect, original)) ||
                remaining.some(
                  (other) => other !== target && sharesRow(rect, other.rect),
                )),
            );
      const offset = 6;
      const rowStart = remaining
        .filter((other) => other === target || sharesRow(rect, other.rect))
        .reduce(
          (start, other) =>
            rtl
              ? Math.max(start, other.rect.right)
              : Math.min(start, other.rect.left),
          rtl ? rect.right : rect.left,
        );
      const lineWidth =
        !before && !vertical ? (original?.width ?? rect.width) : rect.width;
      const x = vertical
        ? Boolean(before) !== rtl
          ? rect.left - offset
          : rect.right + offset
        : !before
          ? rowStart - (rtl ? lineWidth : 0)
          : rect.left;
      const y = vertical
        ? rect.top
        : before
          ? rect.top - offset
          : rect.bottom + offset;
      marker.hidden = false;
      marker.dataset.axis = vertical ? "inline" : "block";
      marker.style.transform = `translate(${String(x - boardRect.left)}px, ${String(y - boardRect.top)}px)`;
      marker.style.width = `${String(vertical ? 3 : lineWidth)}px`;
      marker.style.height = `${String(vertical ? rect.height : 3)}px`;
    };
    showLine();
    if (lift.mode === "keyboard")
      marker.scrollIntoView({ block: "nearest", inline: "nearest" });
    const observer = new ResizeObserver(showLine);
    observer.observe(board);
    return () => {
      observer.disconnect();
    };
  });

  useEffect(() => {
    const cancel = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || !pointer.current) return;
      event.preventDefault();
      finish(false);
    };
    document.addEventListener("keydown", cancel);
    return () => {
      document.removeEventListener("keydown", cancel);
    };
  });

  useEffect(
    () => () => {
      if (pointer.current) cancelAnimationFrame(pointer.current.frame);
    },
    [],
  );

  function track(moving: PointerMove) {
    const current = draft.current;
    if (!current) return;
    const rect = moving.slot.getBoundingClientRect();
    const inOriginalSlot =
      moving.x >= rect.left &&
      moving.x <= rect.right &&
      moving.y >= rect.top &&
      moving.y <= rect.bottom;
    const index = inOriginalSlot
      ? items.findIndex(({ id }) => id === moving.id)
      : positionAtPointer(moving, rect);
    const left = Math.max(
      0,
      Math.min(
        document.documentElement.clientWidth - rect.width,
        moving.x - moving.shiftX,
      ),
    );
    moving.surface.style.transform = `translate(${String(left - rect.left)}px, ${String(moving.y - rect.top - moving.shiftY)}px)`;
    if (index !== undefined && index !== current.index)
      changeLift({ ...current, index });
  }

  function positionAtPointer(moving: PointerMove, rect: DOMRect) {
    const options = candidates(moving.id);
    let nearest = options[0];
    let closest = Infinity;
    for (const candidate of options) {
      const bounds = candidate.rect;
      const dx = Math.max(bounds.left - moving.x, 0, moving.x - bounds.right);
      const dy = Math.max(bounds.top - moving.y, 0, moving.y - bounds.bottom);
      const distance = Math.hypot(dx, dy);
      if (distance >= closest) continue;
      closest = distance;
      nearest = candidate;
    }
    if (!nearest) return;
    const bounds = nearest.rect;
    const inline =
      sharesRow(bounds, rect) ||
      options.some(
        (other) => nearest !== other && sharesRow(bounds, other.rect),
      );
    const rtl = getComputedStyle(moving.slot).direction === "rtl";
    const after = inline
      ? moving.x >= bounds.left + bounds.width / 2 !== rtl
      : moving.y >= bounds.top + bounds.height / 2;
    return nearest.index + Number(after);
  }

  function startPointer(event: PointerEvent<HTMLButtonElement>, item: T) {
    if (
      event.button !== 0 ||
      !event.isPrimary ||
      pointer.current ||
      draft.current ||
      items.length < 2
    )
      return;
    const element = slot(item.id);
    const surface = element?.querySelector<HTMLElement>(
      "[data-column-surface]",
    );
    if (!element || !surface || !root.current) return;
    const animation = settlements.current.get(surface);
    const visible =
      animation && motionAllowed()
        ? surface.getBoundingClientRect()
        : undefined;
    animation?.cancel();
    const rect = surface.getBoundingClientRect();
    if (visible && (visible.x !== rect.x || visible.y !== rect.y))
      surface.style.transform = `translate(${String(visible.x - rect.x)}px, ${String(visible.y - rect.y)}px)`;
    root.current.setPointerCapture(event.pointerId);
    pointer.current = {
      id: item.id,
      pointerId: event.pointerId,
      capture: root.current,
      slot: element,
      surface,
      startX: event.clientX,
      startY: event.clientY,
      x: event.clientX,
      y: event.clientY,
      shiftX: event.clientX - (visible ?? rect).left,
      shiftY: event.clientY - (visible ?? rect).top,
      frame: 0,
    };
  }

  function movePointer(event: PointerEvent<HTMLDivElement>) {
    const moving = pointer.current;
    if (!moving || event.pointerId !== moving.pointerId) return;
    moving.x = event.clientX;
    moving.y = event.clientY;
    if (
      draft.current ||
      Math.hypot(moving.x - moving.startX, moving.y - moving.startY) < 4
    )
      return;
    changeLift({
      id: moving.id,
      index: items.findIndex(({ id }) => id === moving.id),
      mode: "pointer",
    });
    const scroller = scrollSurface(moving.slot);
    let lastX: number | undefined;
    let lastY: number | undefined;
    const tick = () => {
      const bounds =
        scroller instanceof HTMLElement
          ? scroller.getBoundingClientRect()
          : { top: 0, bottom: innerHeight };
      const top = Math.max(bounds.top, 0) + 68;
      const bottom = Math.min(bounds.bottom, innerHeight) - 52;
      const speed =
        moving.y > bottom
          ? Math.min(20, (moving.y - bottom) / 4)
          : moving.y < top
            ? Math.max(-20, (moving.y - top) / 4)
            : 0;
      if (speed) scroller.scrollBy(0, speed);
      if (speed || lastX !== moving.x || lastY !== moving.y) {
        track(moving);
        lastX = moving.x;
        lastY = moving.y;
      }
      moving.frame = requestAnimationFrame(tick);
    };
    moving.frame = requestAnimationFrame(tick);
  }

  function endPointer(event: PointerEvent<HTMLDivElement>, commit: boolean) {
    const moving = pointer.current;
    if (!moving || event.pointerId !== moving.pointerId) return;
    if (commit && draft.current) {
      moving.x = event.clientX;
      moving.y = event.clientY;
      track(moving);
    }
    finish(commit);
  }

  function keyboard(event: KeyboardEvent<HTMLButtonElement>, item: T) {
    if (pointer.current) return;
    const current = draft.current;
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (event.repeat || items.length < 2) return;
      if (current?.id === item.id) finish(true);
      else {
        const next: Lift = {
          id: item.id,
          index: items.indexOf(item),
          mode: "keyboard",
        };
        changeLift(next);
        say(
          t("ui.widgetPatterns.widgetGrid.columnLifted", {
            widget: title(item.kind, item.id),
            position: number(next.index + 1, { useGrouping: false }),
            count: number(items.length, { useGrouping: false }),
          }),
        );
      }
      return;
    }
    if (current?.id !== item.id) return;
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      finish(false);
      return;
    }
    const direction =
      getComputedStyle(event.currentTarget).direction === "rtl" ? -1 : 1;
    const destination: Record<string, number> = {
      ArrowUp: current.index - 1,
      ArrowDown: current.index + 1,
      ArrowLeft: current.index - direction,
      ArrowRight: current.index + direction,
      Home: 0,
      End: items.length - 1,
    };
    const nextIndex = Object.hasOwn(destination, event.key)
      ? destination[event.key]
      : undefined;
    if (nextIndex === undefined) return;
    event.preventDefault();
    const index = Math.max(0, Math.min(items.length - 1, nextIndex));
    if (index === current.index) return;
    const next = { ...current, index };
    changeLift(next);
    mentionPosition(next);
  }

  return {
    root,
    line,
    lift,
    startPointer,
    movePointer,
    endPointer,
    keyboard,
    cancelKeyboard: (id: string) => {
      if (draft.current?.id === id && draft.current.mode === "keyboard")
        finish(false);
    },
    recoverFocus: (id: string) => {
      focusNext.current = id;
    },
  };
}

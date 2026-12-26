import { useTranslations } from "#translator";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type FocusEvent,
  type KeyboardEvent,
  type PointerEvent,
  type RefObject,
} from "react";
import { useFormats } from "../../format";
import {
  moveWidget,
  restoreWidgetPosition,
  type WidgetGridItem,
} from "./layout";

type PointerDrag = {
  key: string;
  pointerId: number;
  before: readonly string[];
  x: number;
  y: number;
  startX: number;
  startY: number;
  grabX: number;
  grabY: number;
  last?: { x: number; y: number };
  live: boolean;
  frame: number;
};

export const motionAllowed = () =>
  document.documentElement.dataset.motion !== "reduce" &&
  !matchMedia("(prefers-reduced-motion: reduce)").matches;

export function useGridMotion(root: RefObject<HTMLDivElement | null>) {
  const positions = useRef<Map<HTMLElement, DOMRect> | null>(null);
  const animations = useRef(new WeakMap<HTMLElement, Animation>());
  const entering = useRef(new Set<string>());
  const duration = (element: HTMLElement, appearance: boolean) => {
    const raw = getComputedStyle(element).getPropertyValue(
      appearance ? "--widget-grid-enter-size" : "--widget-grid-motion-size",
    );
    return Number.parseFloat(raw) || (appearance ? 220 : 200);
  };
  const stop = (element: HTMLElement) => {
    animations.current.get(element)?.cancel();
  };
  const animate = (
    element: HTMLElement,
    from: Keyframe,
    to: Keyframe,
    appearance = false,
  ) => {
    stop(element);
    if (!motionAllowed()) return;
    animations.current.set(
      element,
      element.animate([from, to], {
        duration: duration(element, appearance),
        easing: getComputedStyle(element)
          .getPropertyValue("--easing-out")
          .trim(),
      }),
    );
  };
  const capture = (
    excluded?: string,
    dragged?: { key: string; rect: DOMRect },
  ) => {
    if (!root.current || !motionAllowed()) return;
    const elements = Array.from(
      root.current.querySelectorAll<HTMLElement>("[data-grid-motion]"),
    );
    positions.current = new Map(
      elements
        .filter(
          (element) =>
            element.dataset.gridItem !== excluded || excluded == null,
        )
        .map((element) => [
          element,
          dragged && element.dataset.gridItem === dragged.key
            ? dragged.rect
            : element.getBoundingClientRect(),
        ]),
    );
  };
  useLayoutEffect(() => {
    const first = positions.current;
    positions.current = null;
    const last = [...(first ?? [])].flatMap(([element, rect]) => {
      if (!element.isConnected) return [];
      stop(element);
      const next = element.getBoundingClientRect();
      return [{ element, x: rect.x - next.x, y: rect.y - next.y }];
    });
    for (const { element, x, y } of last) {
      if (Math.abs(x) > 0.5 || Math.abs(y) > 0.5) {
        animate(
          element,
          { transform: `translate(${String(x)}px, ${String(y)}px)` },
          { transform: "none" },
        );
      }
    }
    for (const key of entering.current) {
      const surface = root.current?.querySelector<HTMLElement>(
        `[data-grid-item="${CSS.escape(key)}"] [data-grid-surface]`,
      );
      if (surface)
        animate(
          surface,
          { opacity: 0, scale: 0.97 },
          { opacity: 1, scale: 1 },
          true,
        );
    }
    entering.current.clear();
  });
  return {
    capture,
    animate,
    stop,
    enter: (key: string) => {
      entering.current.add(key);
    },
  };
}

export function useWidgetReorder({
  grid,
  items,
  update,
  say,
  title,
  capture,
  animate,
  stop,
}: {
  grid: RefObject<HTMLDivElement | null>;
  items: readonly WidgetGridItem[];
  update: (items: readonly WidgetGridItem[]) => void;
  say: (message: string) => void;
  title: (item: WidgetGridItem) => string;
} & ReturnType<typeof useGridMotion>) {
  const t = useTranslations();
  const { number } = useFormats();
  const [lifted, setLifted] = useState<string>();
  const [dragging, setDragging] = useState(false);
  const activePointer = useRef<PointerDrag | null>(null);
  const activeKeyboard = useRef<{
    key: string;
    before: readonly string[];
  } | null>(null);
  const refocus = useRef<string | undefined>(undefined);
  const currentItems = useRef(items);

  function element(key: string) {
    return grid.current?.querySelector<HTMLElement>(
      `[data-grid-item="${CSS.escape(key)}"]`,
    );
  }

  useLayoutEffect(() => {
    currentItems.current = items;
    if (refocus.current) {
      element(refocus.current)
        ?.querySelector<HTMLElement>("[data-grid-grip]")
        ?.focus({ preventScroll: true });
      refocus.current = undefined;
    }
  });

  function track() {
    const pointer = activePointer.current;
    const board = grid.current;
    if (!pointer?.live || !board) return;
    const card = element(pointer.key)?.querySelector<HTMLElement>(
      "[data-grid-surface]",
    );
    const slot = card?.parentElement;
    if (!card || !slot) return;
    const rect = board.getBoundingClientRect();
    const x = pointer.x - rect.left;
    const y = pointer.y - rect.top;
    card.style.transform = `translate(${String(x - pointer.grabX - slot.offsetLeft)}px, ${String(y - pointer.grabY - slot.offsetTop)}px)`;
    if (pointer.last && Math.hypot(x - pointer.last.x, y - pointer.last.y) < 12)
      return;

    const from = currentItems.current.findIndex(
      (item) => item.key === pointer.key,
    );
    const candidates = Array.from(board.children).filter(
      (child): child is HTMLElement =>
        child instanceof HTMLElement &&
        child.dataset.gridItem != null &&
        child !== slot,
    );
    const to = candidates.filter((item) => {
      const within = y - item.offsetTop;
      if (within >= item.offsetHeight) return true;
      if (within < 0) return false;
      return item.offsetWidth > board.clientWidth * 0.9
        ? within > item.offsetHeight / 2
        : x > item.offsetLeft + item.offsetWidth / 2;
    }).length;
    if (from === to || from < 0) return;
    pointer.last = { x, y };
    capture(pointer.key);
    currentItems.current = moveWidget(currentItems.current, from, to);
    update(currentItems.current);
  }

  function runFrame() {
    const pointer = activePointer.current;
    if (!pointer) return;
    const edge = 56;
    const lowerEdge = window.innerHeight - edge;
    if (pointer.y < edge)
      window.scrollBy(0, Math.round((pointer.y - edge) / 4));
    else if (pointer.y > lowerEdge)
      window.scrollBy(0, Math.round((pointer.y - lowerEdge) / 4));
    track();
    pointer.frame = requestAnimationFrame(runFrame);
  }

  function finishPointer(commit: boolean) {
    const pointer = activePointer.current;
    if (!pointer) return;
    activePointer.current = null;
    cancelAnimationFrame(pointer.frame);
    // Native release on pointerup avoids a late lostpointercapture from Escape
    // canceling the next drag, which can reuse the same pointer ID.
    if (!pointer.live) return;

    const card = element(pointer.key)?.querySelector<HTMLElement>(
      "[data-grid-surface]",
    );
    if (!commit)
      capture(
        undefined,
        card
          ? { key: pointer.key, rect: card.getBoundingClientRect() }
          : undefined,
      );
    if (card) {
      const from = card.style.transform;
      card.style.removeProperty("transform");
      if (commit && from)
        animate(card, { transform: from }, { transform: "none" });
    }
    const current = currentItems.current;
    const layout = commit
      ? current
      : restoreWidgetPosition(current, pointer.before, pointer.key);
    if (!commit) update(layout);
    const index = layout.findIndex((item) => item.key === pointer.key);
    setLifted(undefined);
    setDragging(false);
    const item = layout[index];
    if (item)
      say(
        commit
          ? t("ui.widgetPatterns.widgetGrid.dragMovedTo", {
              widget: title(item),
              position: number(index + 1, { useGrouping: false }),
              count: number(layout.length, { useGrouping: false }),
            })
          : t("ui.widgetPatterns.widgetGrid.dragCanceledAt", {
              widget: title(item),
              position: number(index + 1, { useGrouping: false }),
              count: number(layout.length, { useGrouping: false }),
            }),
      );
  }

  useEffect(() => {
    const onEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key !== "Escape" || !activePointer.current) return;
      event.preventDefault();
      finishPointer(false);
    };
    document.addEventListener("keydown", onEscape);
    return () => {
      document.removeEventListener("keydown", onEscape);
    };
  });

  useEffect(
    () => () => {
      if (activePointer.current)
        cancelAnimationFrame(activePointer.current.frame);
    },
    [],
  );

  function startPointer(event: PointerEvent<HTMLButtonElement>, key: string) {
    if (
      event.button !== 0 ||
      !event.isPrimary ||
      activePointer.current ||
      activeKeyboard.current
    )
      return;
    const slot = element(key)
      ?.querySelector<HTMLElement>("[data-grid-surface]")
      ?.getBoundingClientRect();
    const board = grid.current;
    if (!slot || !board) return;
    event.preventDefault();
    board.setPointerCapture(event.pointerId);
    activePointer.current = {
      key,
      pointerId: event.pointerId,
      before: items.map((item) => item.key),
      x: event.clientX,
      y: event.clientY,
      startX: event.clientX,
      startY: event.clientY,
      grabX: event.clientX - slot.left,
      grabY: event.clientY - slot.top,
      frame: 0,
      live: false,
    };
  }

  function movePointer(event: PointerEvent<HTMLDivElement>) {
    const pointer = activePointer.current;
    if (!pointer || event.pointerId !== pointer.pointerId) return;
    pointer.x = event.clientX;
    pointer.y = event.clientY;
    if (
      !pointer.live &&
      Math.hypot(pointer.x - pointer.startX, pointer.y - pointer.startY) >= 4
    ) {
      const slot = element(pointer.key);
      const card = slot?.querySelector<HTMLElement>("[data-grid-surface]");
      if (slot) stop(slot);
      if (card) stop(card);
      pointer.live = true;
      setLifted(pointer.key);
      setDragging(true);
      pointer.frame = requestAnimationFrame(runFrame);
    }
  }

  function finishKeyboard(commit: boolean) {
    const movement = activeKeyboard.current;
    if (!movement) return;
    activeKeyboard.current = null;
    setLifted(undefined);
    const current = currentItems.current;
    const layout = commit
      ? current
      : restoreWidgetPosition(current, movement.before, movement.key);
    if (!commit) {
      refocus.current = movement.key;
      update(layout);
    }
    const index = layout.findIndex((item) => item.key === movement.key);
    const item = layout[index];
    if (item)
      say(
        commit
          ? t("ui.widgetPatterns.widgetGrid.dragDroppedAt", {
              widget: title(item),
              position: number(index + 1, { useGrouping: false }),
              count: number(layout.length, { useGrouping: false }),
            })
          : t("ui.widgetPatterns.widgetGrid.dragCanceledAt", {
              widget: title(item),
              position: number(index + 1, { useGrouping: false }),
              count: number(layout.length, { useGrouping: false }),
            }),
      );
  }

  function keyboard(
    event: KeyboardEvent<HTMLButtonElement>,
    item: WidgetGridItem,
  ) {
    if (activePointer.current) return;
    const activate = event.key === " " || event.key === "Enter";
    const index = items.findIndex(({ key }) => key === item.key);
    if (activate) {
      event.preventDefault();
      if (event.repeat) return;
      if (activeKeyboard.current?.key === item.key) {
        finishKeyboard(true);
        return;
      }
      activeKeyboard.current = {
        key: item.key,
        before: items.map(({ key }) => key),
      };
      setLifted(item.key);
      say(
        t("ui.widgetPatterns.widgetGrid.dragLifted", {
          widget: title(item),
          position: number(index + 1, { useGrouping: false }),
          count: number(items.length, { useGrouping: false }),
        }),
      );
      return;
    }
    if (activeKeyboard.current?.key !== item.key) return;
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") event.preventDefault();
      finishKeyboard(event.key === "Tab");
      return;
    }
    const destination = {
      ArrowUp: index - 1,
      ArrowLeft: index - 1,
      ArrowDown: index + 1,
      ArrowRight: index + 1,
      Home: 0,
      End: items.length - 1,
    }[event.key];
    if (destination == null) return;
    event.preventDefault();
    const next = Math.min(Math.max(destination, 0), items.length - 1);
    if (index === next) return;
    refocus.current = item.key;
    update(moveWidget(items, index, next));
    say(
      t("ui.widgetPatterns.widgetGrid.dragMovedTo", {
        widget: title(item),
        position: number(next + 1, { useGrouping: false }),
        count: number(items.length, { useGrouping: false }),
      }),
    );
  }

  function blurKeyboard(event: FocusEvent<HTMLButtonElement>, key: string) {
    if (
      activeKeyboard.current?.key === key &&
      refocus.current !== key &&
      !event.currentTarget.contains(event.relatedTarget)
    )
      finishKeyboard(true);
  }

  function clear() {
    finishPointer(true);
    activeKeyboard.current = null;
    setLifted(undefined);
  }

  return {
    lifted,
    dragging,
    startPointer,
    movePointer,
    keyboard,
    blurKeyboard,
    commitKeyboard: () => {
      finishKeyboard(true);
    },
    clear,
    endPointer: (event: PointerEvent<HTMLDivElement>, commit: boolean) => {
      if (event.pointerId === activePointer.current?.pointerId) {
        if (commit) track();
        finishPointer(commit);
      }
    },
  };
}

"use client";

import {
  announce,
  bindDrag,
  keepFocus,
  prepareAnnouncements,
} from "@ui-sdk/core";
import { Check, Ellipsis, GripVertical } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { Icon } from "../../icon";
import { IconButton } from "../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../primitives/menu";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import styles from "./sortable-list.module.css";

export interface SortableListItem {
  id: string;
  label: string;
  sortable?: boolean;
  leading?: ReactNode;
  trailing?: ReactNode;
}

export interface SortableListZone {
  id: string;
  label: string;
  emptyLabel: string;
}

export interface SortableListEntry extends SortableListItem {
  zone: string;
}

type Status = { text: string; saved?: boolean };
type Place = { zone: string; index: number };
type PointerDrag = {
  height: number;
  top: number;
  initialY: number;
  target: Place;
  row: HTMLElement;
  stop?: () => void;
  settlement?: Animation;
};

function slideDuration(element: HTMLElement) {
  return parseFloat(
    getComputedStyle(element).getPropertyValue(
      "--sortable-list-slide-duration",
    ),
  );
}

function slide(
  element: HTMLElement,
  from: number,
  to: number,
  duration: number,
) {
  return element.animate(
    [{ translate: `0 ${String(from)}px` }, { translate: `0 ${String(to)}px` }],
    {
      duration,
      easing: getComputedStyle(element).getPropertyValue("--easing-out").trim(),
      fill: "both",
    },
  );
}

function useRowMotion(root: { current: HTMLDivElement | null }) {
  const positions = useRef<Map<HTMLElement, number> | null>(null);
  const animations = useRef(new Map<HTMLElement, Animation>());

  function prepare() {
    if (!root.current || slideDuration(root.current) === 0) return;
    positions.current = new Map(
      [
        ...root.current.querySelectorAll<HTMLElement>(
          "[data-sort-motion]:not([data-lifted])",
        ),
      ].map((element) => [element, element.getBoundingClientRect().top]),
    );
  }

  useLayoutEffect(() => {
    const previous = positions.current;
    positions.current = null;
    if (!previous || !root.current) return;
    const duration = slideDuration(root.current);
    for (const element of previous.keys()) {
      animations.current.get(element)?.cancel();
    }
    if (duration === 0) return;
    const moves = [...previous].map(([element, top]) => ({
      element,
      offset: top - element.getBoundingClientRect().top,
    }));
    for (const { element, offset } of moves) {
      if (
        !element.isConnected ||
        element.hasAttribute("data-lifted") ||
        Math.abs(offset) <= 0.5
      )
        continue;
      const animation = slide(element, offset, 0, duration);
      animations.current.set(element, animation);
      animation.onfinish = () => {
        animations.current.delete(element);
        animation.cancel();
      };
    }
  });

  useLayoutEffect(() => {
    if (root.current) prepareAnnouncements(root.current.ownerDocument);
    const active = animations.current;
    return () => {
      for (const animation of active.values()) animation.cancel();
      active.clear();
    };
  }, [root]);

  return prepare;
}

function placeOf(
  items: readonly SortableListEntry[],
  entry: SortableListEntry,
): Place {
  return {
    zone: entry.zone,
    index: items
      .filter((item) => item.zone === entry.zone)
      .findIndex(({ id }) => id === entry.id),
  };
}

function moveEntry(
  items: readonly SortableListEntry[],
  entry: SortableListEntry,
  target: Place,
  zones: readonly SortableListZone[],
) {
  const others = items.filter(({ id }) => id !== entry.id);
  return zones.flatMap(({ id }) => {
    const group = others.filter(({ zone }) => zone === id);
    if (id === target.zone)
      group.splice(target.index, 0, { ...entry, zone: id });
    if (
      id === target.zone &&
      target.zone === entry.zone &&
      group.some((item) => item.sortable === false)
    ) {
      const movable = group.filter((item) => item.sortable !== false);
      return items
        .filter((item) => item.zone === id)
        .map((item) =>
          item.sortable === false ? item : (movable.shift() ?? item),
        );
    }
    return group;
  });
}

function SavedLine({ status }: { status: Status }) {
  return (
    <p className={styles.status} data-sort-status="">
      {status.saved && <Icon icon={Check} className={styles.check} />}
      {status.text}
    </p>
  );
}

export interface SortableListLabels {
  /** Describes every grip: how to reorder with the keyboard. */
  instructions: string;
  /** Names a row's grip, given the item label. */
  reorder: (item: string) => string;
  /** A one-based position and its zone's count, with the zone label when the item changed zones. */
  position: (position: number, count: number, zone?: string) => string;
  /** Announced on pick-up, given the item label and its `position` text. */
  pickedUp: (item: string, position: string) => string;
  /** Announced after each keyboard move, given the `position` text. */
  moved: (position: string) => string;
  /** Announced on drop, given the item label and its `position` text. */
  dropped: (item: string, position: string) => string;
  /** Announced on cancel, given the item label and its `position` text. */
  putBack: (item: string, position: string) => string;
}

export interface SortableListProps {
  label: string;
  zones: readonly SortableListZone[];
  items: readonly SortableListEntry[];
  onReorder: (items: SortableListEntry[]) => void;
  savedMessage?: string;
  zoneChangeMessage?: (zone: string) => string;
  zoneHeadingLevel?: 2 | 3;
  disabled?: boolean;
  hideZoneHeading?: boolean;
  labels?: Partial<SortableListLabels>;
}

export function SortableList({
  label,
  zones,
  items,
  onReorder,
  savedMessage,
  zoneChangeMessage,
  zoneHeadingLevel = 3,
  disabled = false,
  hideZoneHeading = false,
  labels: customLabels,
}: SortableListProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const labels: SortableListLabels = {
    instructions: t("ui.patterns.sortableList.instructions"),
    reorder: (item) =>
      t("ui.patterns.sortableList.reorder", { item: `\u2068${item}\u2069` }),
    position: (pos, count, zone) =>
      zone
        ? t("ui.patterns.sortableList.positionIn", {
            position: number(pos, { useGrouping: false }),
            count: number(count, { useGrouping: false }),
            zone,
          })
        : t("ui.patterns.sortableList.position", {
            position: number(pos, { useGrouping: false }),
            count: number(count, { useGrouping: false }),
          }),
    pickedUp: (item, pos) =>
      t("ui.patterns.sortableList.pickedUp", {
        item: `\u2068${item}\u2069`,
        position: pos,
      }),
    moved: (pos) => t("ui.patterns.sortableList.moved", { position: pos }),
    dropped: (item, pos) =>
      t("ui.patterns.sortableList.dropped", {
        item: `\u2068${item}\u2069`,
        position: pos,
      }),
    putBack: (item, pos) =>
      t("ui.patterns.sortableList.putBack", {
        item: `\u2068${item}\u2069`,
        position: pos,
      }),
    ...customLabels,
  };
  const root = useRef<HTMLDivElement>(null);
  const prepare = useRowMotion(root);
  const help = useId();
  const activeDrag = useRef<PointerDrag | null>(null);
  const [pointer, setPointer] = useState<{
    id: string;
    target: Place;
    height: number;
  } | null>(null);
  const [keyboard, setKeyboard] = useState<{
    id: string;
    items: SortableListEntry[];
  } | null>(null);
  const [status, setStatus] = useState<Status>({ text: "" });
  const order = keyboard?.items ?? items;

  function tell(text: string) {
    announce(text, { doc: root.current?.ownerDocument });
    setStatus({ text });
  }

  function position(
    ordered: readonly SortableListEntry[],
    entry: SortableListEntry,
    includeZone: boolean,
  ) {
    const { zone, index } = placeOf(ordered, entry);
    const zoneName = zones.find(({ id }) => id === zone)?.label;
    const count = ordered.filter((item) => item.zone === zone).length;
    return labels.position(
      index + 1,
      count,
      includeZone ? zoneName : undefined,
    );
  }

  function commit(ordered: SortableListEntry[], id: string) {
    const entry = ordered.find((item) => item.id === id);
    if (!entry) return;
    const crossed = entry.zone !== items.find((item) => item.id === id)?.zone;
    const zoneMessage = crossed ? zoneChangeMessage?.(entry.zone) : undefined;
    onReorder(ordered);
    announce(
      `${labels.dropped(entry.label, position(ordered, entry, crossed))}${zoneMessage ? ` ${zoneMessage}` : ""}`,
      {
        doc: root.current?.ownerDocument,
      },
    );
    setStatus({ text: savedMessage ?? "", saved: Boolean(savedMessage) });
  }

  function endPointer(drag: PointerDrag) {
    activeDrag.current = null;
    drag.stop?.();
    drag.settlement?.cancel();
    drag.row.style.translate = "";
    setPointer(null);
  }

  useLayoutEffect(() => {
    const view = root.current?.ownerDocument.defaultView;
    const cancel = () => {
      const drag = activeDrag.current;
      if (drag) endPointer(drag);
    };
    view?.addEventListener("blur", cancel);
    view?.addEventListener("resize", cancel);
    return () => {
      view?.removeEventListener("blur", cancel);
      view?.removeEventListener("resize", cancel);
      activeDrag.current?.stop?.();
      activeDrag.current?.settlement?.cancel();
    };
  }, [root]);

  function startPointer(event: PointerEvent<HTMLButtonElement>, id: string) {
    const host = root.current;
    const entry = items.find((item) => item.id === id);
    const row = event.currentTarget.closest<HTMLElement>("[data-sort-row]");
    if (
      disabled ||
      !host ||
      !entry ||
      !row ||
      event.button !== 0 ||
      !event.isPrimary ||
      activeDrag.current
    )
      return;
    const hostBounds = host.getBoundingClientRect();
    const bounds = row.getBoundingClientRect();
    if (keyboard)
      flushSync(() => {
        setKeyboard(null);
      });
    const drag: PointerDrag = {
      height: bounds.height,
      top: bounds.top - hostBounds.top,
      initialY: event.clientY,
      target: placeOf(items, entry),
      row,
    };
    activeDrag.current = drag;
    row.style.translate = `0 ${String(drag.top)}px`;
    setStatus({ text: "" });
    setPointer({
      id: entry.id,
      target: drag.target,
      height: hostBounds.height,
    });

    const headings = host.querySelectorAll<HTMLElement>("[data-sort-heading]");
    const destinations = zones.map(({ id }, index) => {
      const group = items.filter((item) => item.zone === id);
      const sameZone = id === entry.zone;
      const count = group.length - Number(sameZone);
      return {
        id,
        headingHeight: hideZoneHeading ? 0 : headings.item(index).offsetHeight,
        count,
        first: sameZone
          ? group.findIndex((item) => item.sortable !== false)
          : 0,
        last: sameZone
          ? group.findLastIndex((item) => item.sortable !== false)
          : count,
      };
    });

    const move = (clientY: number) => {
      const top = Math.max(
        -drag.height * 0.4,
        Math.min(
          host.getBoundingClientRect().height - drag.height * 0.6,
          drag.top + clientY - drag.initialY,
        ),
      );
      drag.row.style.translate = `0 ${String(top)}px`;
      const center = top + drag.height / 2;
      let offset = 0;
      for (const [
        i,
        { id, headingHeight, count, first, last },
      ] of destinations.entries()) {
        const next = offset + headingHeight + Math.max(count, 1) * drag.height;
        if (center < next + headingHeight / 2 || i === zones.length - 1) {
          const index = Math.max(
            first,
            Math.min(
              last,
              Math.round(
                (center - offset - headingHeight - drag.height / 2) /
                  drag.height,
              ),
            ),
          );
          if (drag.target.zone !== id || drag.target.index !== index) {
            prepare();
            drag.target = { zone: id, index };
            setPointer({
              id: entry.id,
              target: drag.target,
              height: hostBounds.height,
            });
          }
          return;
        }
        offset = next;
      }
    };

    drag.stop = bindDrag(event.currentTarget, event.nativeEvent, {
      cancelOnEscape: true,
      onMove: ({ y }) => {
        move(y);
      },
      onEnd: (_event, canceled) => {
        if (canceled) {
          endPointer(drag);
          return;
        }
        // The SDK can deliver its last movement and drop in the same frame.
        flushSync(() => {
          setPointer({
            id: entry.id,
            target: drag.target,
            height: hostBounds.height,
          });
        });
        const slot = host.querySelector<HTMLElement>("[data-sort-slot]");
        const finish = () => {
          if (activeDrag.current !== drag) return;
          const grip = row.querySelector<HTMLButtonElement>("[data-sort-grip]");
          const focused = row.ownerDocument.activeElement === grip;
          endPointer(drag);
          commit(moveEntry(items, entry, drag.target, zones), entry.id);
          if (focused && grip) keepFocus(() => grip);
        };
        const duration = slideDuration(host);
        if (!slot || duration === 0) {
          finish();
          return;
        }
        const top = host.getBoundingClientRect().top;
        drag.settlement = slide(
          row,
          row.getBoundingClientRect().top - top,
          // The slot may still be sliding from its old zone.
          slot.offsetTop,
          duration,
        );
        drag.settlement.onfinish = finish;
      },
    });
  }

  function cancelKeyboard() {
    if (!keyboard) return;
    prepare();
    setKeyboard(null);
    const entry = items.find(({ id }) => id === keyboard.id);
    if (entry) tell(labels.putBack(entry.label, position(items, entry, true)));
  }

  function toggleKeyboard(entry: SortableListEntry) {
    if (disabled || activeDrag.current) return;
    if (keyboard?.id === entry.id) {
      setKeyboard(null);
      commit(keyboard.items, entry.id);
      return;
    }
    setKeyboard({ id: entry.id, items: [...items] });
    tell(labels.pickedUp(entry.label, position(items, entry, true)));
  }

  function keyDown(
    event: KeyboardEvent<HTMLButtonElement>,
    entry: SortableListEntry,
  ) {
    const drag = activeDrag.current;
    if (drag) {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        endPointer(drag);
      }
      return;
    }
    const focused = event.currentTarget;
    const grabbed = keyboard?.id === entry.id;
    if (event.key === " " || event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat) toggleKeyboard(entry);
      return;
    }
    if (event.key === "Escape" && keyboard) {
      event.preventDefault();
      event.stopPropagation();
      cancelKeyboard();
      keepFocus(() => focused);
      return;
    }
    if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
    event.preventDefault();
    const delta = event.key === "ArrowUp" ? -1 : 1;
    if (!grabbed) {
      const grips = [
        ...(root.current?.querySelectorAll<HTMLButtonElement>(
          "[data-sort-grip]",
        ) ?? []),
      ];
      const next = grips.indexOf(focused) + delta;
      if (next >= 0) grips.at(next)?.focus();
      return;
    }
    const { zone, index } = placeOf(order, entry);
    const zoneItems = order.filter((item) => item.zone === zone);
    let indexToMoveTo = index + delta;
    while (zoneItems[indexToMoveTo]?.sortable === false) indexToMoveTo += delta;
    let target = { zone, index: indexToMoveTo };
    if (target.index < 0 || target.index >= zoneItems.length) {
      const nextZone = zones[zones.findIndex(({ id }) => id === zone) + delta];
      if (!nextZone) return;
      target = {
        zone: nextZone.id,
        index:
          delta > 0
            ? 0
            : order.filter((item) => item.zone === nextZone.id).length,
      };
    }
    const next = moveEntry(order, entry, target, zones);
    const moved = { ...entry, zone: target.zone };
    prepare();
    setKeyboard({ id: entry.id, items: next });
    keepFocus(() => focused);
    tell(labels.moved(position(next, moved, target.zone !== zone)));
  }

  function renderRow(entry: SortableListEntry) {
    const grabbed = keyboard?.id === entry.id;
    return (
      <div
        key={`item:${entry.id}`}
        role="listitem"
        className={styles.row}
        data-sort-row=""
        data-sort-motion=""
        data-lifted={pointer?.id === entry.id || undefined}
        data-grabbed={grabbed || undefined}
      >
        <div className={styles.inner}>
          {entry.sortable === false ? (
            <span className={styles.gripSpace} />
          ) : (
            <button
              type="button"
              className={styles.grip}
              data-sort-grip=""
              disabled={disabled}
              aria-label={labels.reorder(entry.label)}
              aria-describedby={help}
              aria-pressed={grabbed}
              onPointerDown={(event) => {
                startPointer(event, entry.id);
              }}
              onClick={(event) => {
                if (event.detail === 0) toggleKeyboard(entry);
              }}
              onKeyDown={(event) => {
                keyDown(event, entry);
              }}
            >
              <Icon icon={GripVertical} className={styles.glyph} />
            </button>
          )}
          {entry.leading}
          <span className={styles.name}>{entry.label}</span>
          {entry.trailing}
        </div>
      </div>
    );
  }

  const ZoneHeading = zoneHeadingLevel === 2 ? "h2" : "h3";
  const children = zones.flatMap((zone, zoneIndex) => {
    const entries = order.filter((entry) => entry.zone === zone.id);
    const visible = entries.filter((entry) => entry.id !== pointer?.id);
    const slotBefore =
      pointer?.target.zone === zone.id
        ? visible[pointer.target.index]?.id
        : undefined;
    const slot = (
      <div
        key="destination"
        className={styles.slot}
        data-sort-slot=""
        data-sort-motion=""
        aria-hidden="true"
      />
    );
    const rows = entries.flatMap((entry) =>
      entry.id === slotBefore ? [slot, renderRow(entry)] : [renderRow(entry)],
    );
    if (pointer?.target.zone === zone.id && !slotBefore) rows.push(slot);
    if (visible.length === 0 && pointer?.target.zone !== zone.id) {
      rows.push(
        <div key={`empty:${zone.id}`} role="listitem" className={styles.empty}>
          {zone.emptyLabel}
        </div>,
      );
    }
    return hideZoneHeading
      ? rows
      : [
          <div
            key={`heading:${zone.id}`}
            role="listitem"
            className={styles.heading}
            data-first={zoneIndex === 0 || undefined}
            data-sort-heading=""
            data-sort-motion=""
          >
            <ZoneHeading>{zone.label}</ZoneHeading>
          </div>,
          ...rows,
        ];
  });

  return (
    <div className={styles.sortable}>
      <VisuallyHidden id={help}>{labels.instructions}</VisuallyHidden>
      <div
        ref={root}
        role="list"
        aria-label={label}
        className={styles.list}
        style={{ minHeight: pointer?.height }}
        onBlur={(event) => {
          if (!keyboard || event.currentTarget.contains(event.relatedTarget))
            return;
          const list = event.currentTarget;
          requestAnimationFrame(() => {
            if (!list.contains(list.ownerDocument.activeElement))
              cancelKeyboard();
          });
        }}
      >
        {children}
      </div>
      <SavedLine status={status} />
    </div>
  );
}

export interface SortableMoveListLabels {
  /** Names a row's menu, given the item label. */
  move: (item: string) => string;
  moveUp: string;
  moveDown: string;
  moveToTop: string;
  alreadyFirst: string;
  alreadyLast: string;
  /** Announced after a move up or down, given the item label, direction, one-based position and count. */
  moved: (
    item: string,
    direction: "up" | "down",
    position: number,
    count: number,
  ) => string;
  /** Announced after a move to the top, given the item label. */
  movedToTop: (item: string) => string;
  /** Announced on save when `savedMessage` is absent. */
  saved: string;
}

export interface SortableMoveListProps {
  label: string;
  items: readonly SortableListItem[];
  onReorder: (items: SortableListItem[]) => void;
  onSave?: () => void;
  savedMessage?: string;
  header?: (save: () => void) => ReactNode;
  labels?: Partial<SortableMoveListLabels>;
}

export function SortableMoveList({
  label,
  items,
  onReorder,
  savedMessage,
  header,
  onSave,
  labels: customLabels,
}: SortableMoveListProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const labels: SortableMoveListLabels = {
    move: (item) =>
      t("ui.patterns.sortableList.move", { item: `\u2068${item}\u2069` }),
    moveUp: t("ui.patterns.sortableList.moveUp"),
    moveDown: t("ui.patterns.sortableList.moveDown"),
    moveToTop: t("ui.patterns.sortableList.moveToTop"),
    alreadyFirst: t("ui.patterns.sortableList.alreadyFirst"),
    alreadyLast: t("ui.patterns.sortableList.alreadyLast"),
    moved: (item, direction, pos, count) =>
      t(
        direction === "up"
          ? "ui.patterns.sortableList.movedUp"
          : "ui.patterns.sortableList.movedDown",
        {
          item: `\u2068${item}\u2069`,
          position: number(pos, { useGrouping: false }),
          count: number(count, { useGrouping: false }),
        },
      ),
    movedToTop: (item) =>
      t("ui.patterns.sortableList.movedToTop", {
        item: `\u2068${item}\u2069`,
      }),
    saved: t("ui.patterns.sortableList.saved"),
    ...customLabels,
  };
  const root = useRef<HTMLDivElement>(null);
  const prepare = useRowMotion(root);
  const [status, setStatus] = useState<Status>({ text: "" });
  const options = [
    { value: "up", label: labels.moveUp, offset: -1, direction: "up" },
    { value: "down", label: labels.moveDown, offset: 1, direction: "down" },
    { value: "top", label: labels.moveToTop, offset: null, direction: null },
  ] as const;

  function save() {
    onSave?.();
    announce(savedMessage ?? labels.saved);
    setStatus({ text: savedMessage ?? "", saved: Boolean(savedMessage) });
  }

  function move(
    item: SortableListItem,
    to: number,
    direction: "up" | "down" | null,
  ) {
    prepare();
    const order = items.filter(({ id }) => id !== item.id);
    order.splice(to, 0, item);
    onReorder(order);
    const text = direction
      ? labels.moved(item.label, direction, to + 1, items.length)
      : labels.movedToTop(item.label);
    announce(text, { doc: root.current?.ownerDocument });
    setStatus({ text });
  }

  return (
    <>
      {header?.(save)}
      <div
        ref={root}
        className={styles.moveList}
        role="list"
        aria-label={label}
      >
        {items.map((item, index) => (
          <div
            key={item.id}
            role="listitem"
            className={styles.moveRow}
            data-sort-motion=""
          >
            {item.leading && (
              <span className={styles.moveIcon}>{item.leading}</span>
            )}
            <span className={styles.name}>{item.label}</span>
            {item.trailing}
            <Menu presentation="popover">
              <MenuTrigger
                render={
                  <IconButton icon={Ellipsis} label={labels.move(item.label)} />
                }
              />
              <MenuContent align="end" variant="actions">
                {options.map((option) => {
                  const to = option.offset === null ? 0 : index + option.offset;
                  const disabled = to < 0 || to >= items.length || to === index;
                  return (
                    <MenuItem
                      key={option.value}
                      value={option.value}
                      disabled={disabled}
                      onSelect={() => {
                        move(item, to, option.direction);
                      }}
                    >
                      <span className={styles.moveAction}>
                        <span>{option.label}</span>
                        {disabled && (
                          <small className={styles.reason}>
                            {to >= items.length
                              ? labels.alreadyLast
                              : labels.alreadyFirst}
                          </small>
                        )}
                      </span>
                    </MenuItem>
                  );
                })}
              </MenuContent>
            </Menu>
          </div>
        ))}
      </div>
      <SavedLine status={status} />
    </>
  );
}

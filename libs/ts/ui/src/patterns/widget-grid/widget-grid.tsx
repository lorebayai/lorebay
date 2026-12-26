"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import {
  GripVertical,
  LayoutGrid,
  Plus,
  RotateCcw,
  Smartphone,
} from "lucide-react";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { Tag } from "../../primitives/tag";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastProgress,
  ToastRegion,
  type ToastRegionProps,
  ToastTitle,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
} from "../../primitives/popover";
import { PageHeader } from "../page-header";
import type {
  WidgetFrameMenuProps,
  WidgetFrameProps,
  WidgetFrameSize,
} from "../widget-frame";
import {
  moveWidget,
  placeWidgets,
  templateChanges,
  widgetSizes,
  type WidgetGridItem,
  type WidgetGridItemInput,
  type WidgetGridTemplate,
  type WidgetGridValue,
} from "./layout";
import { motionAllowed, useGridMotion, useWidgetReorder } from "./reorder";
import { widgetGridLabels, type WidgetGridLabels } from "./labels";
import { WidgetGridControls } from "./widget-grid-controls";
import {
  renderWidgetGridFeedback,
  useWidgetGridFeedback,
} from "./widget-grid-feedback";
import styles from "./widget-grid.module.css";

type BoardFrameProps = Pick<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "size"
  | "className"
  | "cardClassName"
  | "headingBefore"
  | "headerActions"
  | "headingLevel"
  | "scope"
  | "menu"
>;

export interface WidgetGridDefinition {
  title: string;
  icon: WidgetFrameProps["icon"];
  sizes?: readonly WidgetGridItem["size"][];
  scopeable?: boolean;
  isHidden?: (item: WidgetGridItem) => boolean;
  menu?: (
    item: WidgetGridItem,
  ) => Pick<WidgetFrameMenuProps, "order" | "onAddToHome" | "disabled">;
  /** Forward frameProps to the widget's WidgetFrame to retain the board's controls. */
  render: (
    item: WidgetGridItem,
    context: {
      size: WidgetFrameSize;
      frameProps: BoardFrameProps;
      /** Saved widgets can present an editable frame even when hidden in the read-only layout. */
      editing: boolean;
    },
  ) => ReactNode;
}

export interface WidgetGridGallery {
  value: WidgetGridValue;
  /** Keys marked New in the current draft. */
  addedKeys?: readonly string[];
  /** Append to the active draft and offer timed Undo within that draft. */
  add: (item: WidgetGridItemInput) => string | undefined;
  remove: (key: string) => void;
  applyTemplate: (id: string) => void;
  close: () => void;
}

export interface WidgetGridConflict {
  author: string;
  message: string;
  seeLabel: string;
  avatar?: ReactNode;
  latest: WidgetGridValue;
}

export type WidgetGridSaveResult =
  | { status: "saved"; value?: WidgetGridValue }
  | { status: "conflict"; conflict: WidgetGridConflict }
  | { status: "error"; message: string };

export interface WidgetGridProps {
  className?: string;
  variant?: "board" | "phone";
  context?: "home" | "overview";
  /** Whether to show the page heading and Edit layout button outside edit mode. */
  showHeader?: boolean;
  /** Use compact widgets and suppress the gallery at narrow widths. */
  compactOnNarrow?: boolean;
  title?: ReactNode;
  description?: ReactNode;
  spaceName?: string;
  labels?: Partial<WidgetGridLabels>;
  value: WidgetGridValue;
  widgets: Readonly<Record<string, WidgetGridDefinition | undefined>>;
  spaces?: readonly { id: string; label: string }[];
  templates?: readonly WidgetGridTemplate[];
  editable?: boolean;
  defaultEditing?: boolean;
  onChange?: (value: WidgetGridValue) => void;
  onSave?: (
    value: WidgetGridValue,
    options: {
      /** The saved layout observed on entry to this edit session. */
      base: WidgetGridValue;
      overwrite?: WidgetGridConflict;
    },
  ) => WidgetGridSaveResult | Promise<WidgetGridSaveResult>;
  renderGallery?: (gallery: WidgetGridGallery) => ReactNode;
  /** Share a latest-only queue with widgets that post their own Board feedback. */
  feedback?: {
    toaster: ReturnType<typeof createToaster<ReactNode>>;
    /** Return null to use the Board's feedback rendering. */
    renderToast?: NonNullable<ToastRegionProps["children"]>;
  };
}

type DepartingWidget = {
  item: WidgetGridItem;
  bounds: CSSProperties;
};

function WidgetContent({
  definition,
  item,
  frameProps,
  editing,
}: {
  definition: WidgetGridDefinition;
  item: WidgetGridItem;
  frameProps: BoardFrameProps;
  editing: boolean;
}) {
  return definition.render(item, {
    size: frameProps.size ?? item.size,
    frameProps,
    editing,
  });
}

function GallerySlot({
  render,
  ...gallery
}: WidgetGridGallery & {
  render: NonNullable<WidgetGridProps["renderGallery"]>;
}) {
  return render(gallery);
}

function position({
  row,
  column,
  span,
}: {
  row: number;
  column: number;
  span: number;
}): CSSProperties {
  return {
    gridRow: row,
    gridColumn: `${String(column)} / span ${String(span)}`,
  };
}

export function WidgetGrid({
  className,
  variant = "board",
  context = "home",
  showHeader = true,
  compactOnNarrow = true,
  title,
  description,
  spaceName,
  labels,
  value,
  widgets,
  spaces = [],
  templates = [],
  editable = true,
  defaultEditing = false,
  onChange,
  onSave,
  renderGallery,
  feedback,
}: WidgetGridProps) {
  const root = useRef<HTMLDivElement>(null);
  const grid = useRef<HTMLDivElement>(null);
  const addButton = useRef<HTMLButtonElement>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const overwriteButton = useRef<HTMLButtonElement>(null);
  const gallery = useRef<HTMLElement>(null);
  const focusAfter = useRef<
    "edit" | "grip" | "add" | "gallery" | "overwrite" | undefined
  >(undefined);
  const focusWidget = useRef<{ key: string; options: boolean } | undefined>(
    undefined,
  );
  const session = useRef(0);
  const transaction = useRef(0);
  const changeLayout = useRef<typeof onChange>(undefined);
  const editBase = useRef(value);
  const inputOrigin = useRef<"pointer" | "keyboard">("keyboard");
  const widgetKey = useRef(0);
  const [added, setAdded] = useState<readonly string[]>([]);
  const savingRef = useRef(false);
  const id = useId();
  const canEdit = editable && Boolean(onChange) && variant === "board";
  const home = context === "home";
  const [draft, setDraft] = useState<WidgetGridValue | null>(
    defaultEditing && canEdit ? value : null,
  );
  const [conflict, setConflict] = useState<WidgetGridConflict>();
  const [departing, setDeparting] = useState<readonly DepartingWidget[]>([]);
  const [saveError, setSaveError] = useState<string>();
  const [saving, setSaving] = useState(false);
  const [galleryState, setGalleryState] = useState<
    "unopened" | "open" | "closed"
  >("unopened");
  const [columns, setColumns] = useState(3);
  const [compactBoard, setCompactBoard] = useState(false);
  const [compactGrid, setCompactGrid] = useState(false);
  const [announcement, say] = useState("");
  const [localToaster] = useState(() => createToaster());
  const toaster = feedback?.toaster ?? localToaster;
  const { dismiss: dismissBoardToast, notify } = useWidgetGridFeedback(
    toaster,
    labels?.undo,
  );
  const activeDraft = canEdit ? draft : null;
  const current = activeDraft ?? value;
  const liveValue = useRef(current);
  const editing = activeDraft != null;
  const editSession = session.current;
  const canShowGallery = !compactBoard && variant === "board";
  const galleryOpen = canShowGallery && galleryState === "open";
  const galleryEpoch = transaction.current;
  const phone = variant === "phone" || (compactOnNarrow && compactGrid);
  const t = useTranslations();
  const { list, number } = useFormats();
  const text = { ...widgetGridLabels(t, context, spaceName), ...labels };
  const definitionFor = (id: string) =>
    Object.hasOwn(widgets, id) ? widgets[id] : undefined;
  const titleOf = (item: WidgetGridItem) =>
    definitionFor(item.id)?.title ?? item.id;
  const known = current.items.filter((item) => definitionFor(item.id));
  const isHidden = (item: WidgetGridItem) =>
    !editing && Boolean(definitionFor(item.id)?.isHidden?.(item));
  const { placement, gaps } = placeWidgets(
    known,
    phone ? 1 : columns,
    isHidden,
  );
  const visible = known.filter((item) => placement.has(item.key));
  const departuresByKey = new Map(
    departing.map((entry) => [entry.item.key, entry]),
  );
  const displayed = [
    ...visible,
    ...departing
      .filter(({ item }) => !placement.has(item.key))
      .map(({ item }) => item),
  ];
  const template = templates.find(
    (candidate) => candidate.id === current.templateId,
  );
  const changes =
    editing && template ? templateChanges(current.items, template) : 0;
  const motion = useGridMotion(root);

  function hasLayoutAccess() {
    return (
      canEdit &&
      Boolean(changeLayout.current) &&
      editSession === session.current
    );
  }

  function canUpdateLayout() {
    return hasLayoutAccess() && !savingRef.current;
  }

  const update = (next: WidgetGridValue) => {
    liveValue.current = next;
    if (editing) setDraft(next);
    else changeLayout.current?.(next);
  };
  const updateItems = (items: readonly WidgetGridItem[]) => {
    update({ ...liveValue.current, items });
  };
  const reorder = useWidgetReorder({
    grid,
    items: known,
    title: titleOf,
    say,
    ...motion,
    update: (ordered) => {
      if (!editing || !canUpdateLayout()) return;
      const current = liveValue.current.items;
      const currentByKey = new Map(current.map((item) => [item.key, item]));
      // A reorder can race a scope change, removal, or gallery add.
      const surviving = ordered.flatMap(({ key }) => {
        const item = currentByKey.get(key);
        return item ? [item] : [];
      });
      const keys = new Set(surviving.map(({ key }) => key));
      const next = surviving[Symbol.iterator]();
      updateItems(
        current.map((item) =>
          keys.has(item.key) ? (next.next().value ?? item) : item,
        ),
      );
    },
  });

  const clearReorder = reorder.clear;
  const exit = useCallback(
    (restoreFocus = true) => {
      dismissBoardToast();
      session.current++;
      transaction.current++;
      savingRef.current = false;
      setSaving(false);
      setAdded([]);
      setDeparting([]);
      focusAfter.current = restoreFocus ? "edit" : undefined;
      focusWidget.current = undefined;
      clearReorder();
      setDraft(null);
      setGalleryState("unopened");
      setConflict(undefined);
      setSaveError(undefined);
    },
    [clearReorder, dismissBoardToast],
  );

  useLayoutEffect(() => {
    const hadAccess = Boolean(changeLayout.current);
    changeLayout.current = canEdit ? onChange : undefined;
    if (hadAccess && !canEdit) {
      exit(false);
      say("");
    }
  }, [canEdit, onChange, exit]);

  useLayoutEffect(
    () => () => {
      changeLayout.current = undefined;
    },
    [],
  );

  useLayoutEffect(() => {
    liveValue.current = current;
    grid.current
      ?.querySelectorAll<HTMLElement>(
        `.${styles.editingCard ?? ""}, [data-grid-card][inert]`,
      )
      .forEach((card) => {
        card.dataset.gridCard = "";
        card.inert = editing;
      });
    const requested = focusAfter.current;
    focusAfter.current = undefined;
    if (requested === "edit") {
      const button = editButton.current;
      const target = button?.getClientRects().length ? button : grid.current;
      target?.focus({ preventScroll: true });
    }
    if (requested === "add") addButton.current?.focus({ preventScroll: true });
    if (requested === "gallery")
      gallery.current?.focus({ preventScroll: true });
    if (requested === "overwrite")
      overwriteButton.current?.focus({ preventScroll: true });
    if (requested === "grip") {
      const target =
        grid.current?.querySelector<HTMLElement>("[data-grid-grip]") ??
        addButton.current ??
        saveButton.current;
      target?.focus({ preventScroll: true });
    }
    const widget = focusWidget.current;
    focusWidget.current = undefined;
    if (widget) {
      const target =
        grid.current?.querySelector<HTMLElement>(
          `[data-grid-item="${CSS.escape(widget.key)}"] ${widget.options ? "[aria-haspopup]" : "[data-grid-grip]"}`,
        ) ?? (editing ? saveButton.current : editButton.current);
      target?.focus({ preventScroll: true });
    }
  });

  useLayoutEffect(() => {
    const board = root.current;
    const element = grid.current;
    if (!board || !element) return;
    const measure = () => {
      const phoneWidth = window.innerWidth < 640;
      const gridWidth = element.getBoundingClientRect().width;
      // The gallery itself changes the grid track's width.
      const compact =
        compactOnNarrow && (phoneWidth || board.clientWidth < 520);
      setCompactBoard(compact);
      const focused = board.ownerDocument.activeElement;
      if (
        compact &&
        focused &&
        (focused === addButton.current || gallery.current?.contains(focused))
      )
        saveButton.current?.focus({ preventScroll: true });
      setColumns(gridWidth < 640 ? 1 : 3);
      setCompactGrid(phoneWidth || gridWidth < 520);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(board);
    observer.observe(element);
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [compactOnNarrow]);

  function edit() {
    if (!canUpdateLayout() || editing) return;
    dismissBoardToast();
    session.current++;
    transaction.current++;
    focusAfter.current = "grip";
    editBase.current = value;
    setDraft(value);
    say(
      t("ui.widgetPatterns.widgetGrid.editingAnnouncement", {
        count: visible.length,
        formatted: number(visible.length, { useGrouping: false }),
      }),
    );
  }

  function closeGallery() {
    if (!editing || !canUpdateLayout()) return;
    focusAfter.current = "add";
    setGalleryState("closed");
  }

  async function save(overwrite?: WidgetGridConflict) {
    if (!editing || !canUpdateLayout()) return;
    if (conflict && !overwrite) {
      overwriteButton.current?.focus({ preventScroll: true });
      return;
    }
    reorder.clear();
    const next = liveValue.current;
    savingRef.current = true;
    setSaving(true);
    setSaveError(undefined);
    try {
      const result = await onSave?.(next, {
        base: editBase.current,
        overwrite,
      });
      if (!hasLayoutAccess()) return;
      if (result?.status === "conflict") {
        focusAfter.current = "overwrite";
        setConflict(result.conflict);
        return;
      }
      if (result?.status === "error") {
        setSaveError(result.message);
        return;
      }
      changeLayout.current?.(result?.value ?? next);
      if (!hasLayoutAccess()) return;
      exit();
      say(
        home
          ? t("ui.widgetPatterns.widgetGrid.homeSaved")
          : spaceName === undefined
            ? t("ui.widgetPatterns.widgetGrid.savedForThisSpace")
            : t("ui.widgetPatterns.widgetGrid.savedForSpace", {
                space: `\u2068${spaceName}\u2069`,
              }),
      );
      if (!home) notify(text.savedForEveryone);
    } catch {
      if (hasLayoutAccess()) setSaveError(text.saveFailed);
    } finally {
      if (hasLayoutAccess()) {
        savingRef.current = false;
        setSaving(false);
      }
    }
  }

  function useLatest() {
    if (!editing || !conflict || !canUpdateLayout()) return;
    changeLayout.current?.(conflict.latest);
    if (!hasLayoutAccess()) return;
    exit();
    notify(text.showingLatest(conflict.author));
  }

  function createItem(item: WidgetGridItemInput): WidgetGridItem {
    let key: string;
    do {
      key = `${id}-widget-${String(++widgetKey.current)}`;
    } while (liveValue.current.items.some((existing) => existing.key === key));
    return { ...item, key };
  }

  function add(item: WidgetGridItemInput) {
    const widget = definitionFor(item.id);
    if (
      !editing ||
      !canUpdateLayout() ||
      !widget ||
      (widget.sizes && !widget.sizes.includes(item.size))
    )
      return;
    reorder.commitKeyboard();
    const next = createItem(item);
    const epoch = transaction.current;
    setAdded((keys) => [...keys, next.key]);
    motion.capture();
    motion.enter(next.key);
    updateItems([...liveValue.current.items, next]);
    say(
      t("ui.widgetPatterns.widgetGrid.addedAt", {
        widget: widget.title,
        position: number(liveValue.current.items.length, {
          useGrouping: false,
        }),
        count: number(liveValue.current.items.length, { useGrouping: false }),
      }),
    );
    notify(text.added(widget.title), () => {
      if (epoch === transaction.current) remove(next.key, false);
    });
    return next.key;
  }

  function applyTemplate(id: string) {
    const template = templates.find((candidate) => candidate.id === id);
    if (!template || !editing || !canUpdateLayout()) return;
    reorder.clear();
    setDeparting([]);
    dismissBoardToast();
    transaction.current++;
    setAdded([]);
    const available = [...liveValue.current.items];
    const items = template.items.map((item) => {
      const index = available.findIndex((existing) => existing.id === item.id);
      const [existing] = index < 0 ? [] : available.splice(index, 1);
      return existing ? { ...item, key: existing.key } : createItem(item);
    });
    motion.capture();
    update({ ...liveValue.current, items, templateId: id });
    say(
      t("ui.widgetPatterns.widgetGrid.templateApplied", {
        context,
        template: `\u2068${template.name}\u2069`,
      }),
    );
  }

  function changeItem(
    key: string,
    changes: Partial<Pick<WidgetGridItem, "size" | "scope">>,
  ) {
    if (!canUpdateLayout()) return;
    reorder.commitKeyboard();
    updateItems(
      liveValue.current.items.map((item) =>
        item.key === key ? { ...item, ...changes } : item,
      ),
    );
  }

  function finishDeparture(entry: DepartingWidget) {
    setDeparting((current) => current.filter((other) => other !== entry));
  }

  function remove(
    key: string,
    withUndo = true,
    pointer = inputOrigin.current === "pointer",
  ) {
    if (!canUpdateLayout()) return;
    const items = liveValue.current.items;
    const index = items.findIndex((item) => item.key === key);
    if (index < 0) return;
    const item = items[index];
    if (!item) return;
    reorder.commitKeyboard();
    const visibleIndex = visible.findIndex((entry) => entry.key === key);
    const nextWidget = visible[visibleIndex + 1] ?? visible[visibleIndex - 1];
    const name = titleOf(item);
    const epoch = transaction.current;
    if (withUndo)
      focusWidget.current = { key: nextWidget?.key ?? "", options: !editing };
    if (pointer && motionAllowed()) {
      const element = grid.current?.querySelector<HTMLElement>(
        `[data-grid-item="${CSS.escape(key)}"]`,
      );
      if (element && grid.current) {
        const rect = element.getBoundingClientRect();
        const gridRect = grid.current.getBoundingClientRect();
        motion.stop(element);
        const surface = element.querySelector<HTMLElement>(
          "[data-grid-surface]",
        );
        if (surface) motion.stop(surface);
        setDeparting((current) => [
          ...current,
          {
            item,
            bounds: {
              left: rect.left - gridRect.left,
              top: rect.top - gridRect.top,
              width: rect.width,
              height: rect.height,
            },
          },
        ]);
      }
      motion.capture(key);
    }
    updateItems(items.filter((entry) => entry.key !== key));
    if (!withUndo) return;
    say(t("ui.widgetPatterns.widgetGrid.removedWithUndo", { widget: name }));
    notify(text.removed(name, editing), () => {
      const current = liveValue.current.items;
      if (
        epoch !== transaction.current ||
        !canUpdateLayout() ||
        current.some((entry) => entry.key === key)
      )
        return;
      const next = [...current];
      const after = items
        .slice(index + 1)
        .find((entry) => current.some((widget) => widget.key === entry.key));
      next.splice(
        after
          ? current.findIndex((entry) => entry.key === after.key)
          : Math.min(index, next.length),
        0,
        item,
      );
      reorder.commitKeyboard();
      motion.capture();
      motion.enter(key);
      setDeparting((current) =>
        current.filter((entry) => entry.item.key !== key),
      );
      updateItems(next);
      say(t("ui.widgetPatterns.widgetGrid.restored", { widget: name }));
    });
  }

  function move(item: WidgetGridItem, by: number) {
    if (!canUpdateLayout()) return;
    const target = visible[visible.indexOf(item) + by];
    if (!target) return;
    reorder.commitKeyboard();
    const items = liveValue.current.items;
    const from = items.findIndex((entry) => entry.key === item.key);
    const to = items.findIndex((entry) => entry.key === target.key);
    updateItems(moveWidget(items, from, to));
    say(
      t("ui.widgetPatterns.widgetGrid.dragMovedTo", {
        widget: titleOf(item),
        position: number(visible.indexOf(target) + 1, { useGrouping: false }),
        count: number(visible.length, { useGrouping: false }),
      }),
    );
  }

  function renderWidget(item: WidgetGridItem, index: number) {
    const definition = definitionFor(item.id);
    const placementForItem = placement.get(item.key);
    const departing = placementForItem
      ? undefined
      : departuresByKey.get(item.key);
    if (!definition || (!placementForItem && !departing)) return null;
    const sizes = definition.sizes ?? widgetSizes;
    const name = definition.title;
    const size = phone ? "phone" : item.size;
    const callerMenu = definition.menu?.(item);
    const allowMenuLayout = canEdit && (editing || home);
    const menu: WidgetFrameMenuProps | undefined = allowMenuLayout
      ? {
          ...callerMenu,
          disabled: saving || callerMenu?.disabled,
          layout: {
            sizes,
            first: index === 0,
            last: index === visible.length - 1,
            onMove: (direction) => {
              move(item, direction === "up" ? -1 : 1);
            },
            onResize: resize,
          },
          remove: {
            label: text.removeFromBoard,
            onRemove: () => {
              remove(item.key);
            },
          },
        }
      : callerMenu;

    function resize(next: WidgetGridItem["size"]) {
      if (!canUpdateLayout() || !sizes.includes(next) || item.size === next)
        return;
      if (document.activeElement?.matches(":focus-visible") !== true)
        motion.capture();
      changeItem(item.key, { size: next });
      say(
        t("ui.widgetPatterns.widgetGrid.resized", { widget: name, size: next }),
      );
    }

    const frameProps: BoardFrameProps = {
      title: name,
      headingLevel: 2,
      icon: definition.icon,
      size,
      className: styles.frame,
      cardClassName: editing ? styles.editingCard : undefined,
      headingBefore: editing && (
        <IconButton
          size="sm"
          icon={GripVertical}
          className={styles.grip}
          data-grid-grip=""
          label={text.move(name)}
          aria-describedby={`${id}-reorder`}
          aria-pressed={reorder.lifted === item.key}
          disabled={saving}
          onPointerDown={(event) => {
            if (canUpdateLayout()) reorder.startPointer(event, item.key);
          }}
          onKeyDown={(event) => {
            if (canUpdateLayout()) reorder.keyboard(event, item);
          }}
          onBlur={(event) => {
            if (canUpdateLayout()) reorder.blurKeyboard(event, item.key);
          }}
        />
      ),
      headerActions:
        editing && added.includes(item.key) ? (
          <Tag variant="plain">{text.newWidget}</Tag>
        ) : !canEdit && item.scope?.length ? (
          item.scope.map((id) => (
            <Tag key={id} variant="plain">
              {spaces.find((space) => space.id === id)?.label ?? id}
            </Tag>
          ))
        ) : undefined,
      scope: canEdit
        ? item.scope?.map((id) => ({
            id,
            label: spaces.find((space) => space.id === id)?.label ?? id,
            onClear: () => {
              changeItem(item.key, {
                scope: item.scope?.filter((space) => space !== id),
              });
            },
          }))
        : undefined,
      menu,
    };

    return (
      <div
        key={item.key}
        data-grid-item={departing ? undefined : item.key}
        data-grid-leaving={departing ? item.key : undefined}
        inert={Boolean(departing) || undefined}
        aria-hidden={Boolean(departing) || undefined}
        data-scoped={Boolean(item.scope?.length) || undefined}
        data-grid-motion={departing ? undefined : ""}
        data-lifted={reorder.lifted === item.key || undefined}
        data-dragging={
          (reorder.dragging && reorder.lifted === item.key) || undefined
        }
        className={styles.widget}
        style={
          placementForItem ? position(placementForItem) : departing?.bounds
        }
        onAnimationEnd={(event) => {
          if (departing && event.currentTarget === event.target)
            finishDeparture(departing);
        }}
      >
        <div
          className={styles.surface}
          data-grid-surface=""
          data-editing={editing || undefined}
        >
          <WidgetContent
            definition={definition}
            item={item}
            frameProps={frameProps}
            editing={editing}
          />
          {editing && (
            <WidgetGridControls
              item={item}
              title={name}
              labels={text}
              allowedSizes={sizes}
              spaces={home && definition.scopeable !== false ? spaces : []}
              disabled={saving}
              onResize={resize}
              onScope={(scope) => {
                if (!canUpdateLayout()) return;
                changeItem(item.key, { scope });
                say(
                  t("ui.widgetPatterns.widgetGrid.showsScope", {
                    widget: name,
                    scope: scope.length
                      ? list(
                          scope.map(
                            (id) =>
                              `\u2068${spaces.find((space) => space.id === id)?.label ?? id}\u2069`,
                          ),
                          "comma",
                        )
                      : t("ui.widgetPatterns.widgetGrid.everySpace"),
                  }),
                );
              }}
              onRemove={(pointer) => {
                remove(item.key, true, pointer);
              }}
            />
          )}
        </div>
      </div>
    );
  }

  return (
    <div
      className={cx(styles.root, className)}
      ref={root}
      data-variant={variant}
      data-editing={editing || undefined}
      onPointerDownCapture={() => {
        inputOrigin.current = "pointer";
      }}
      onKeyDownCapture={() => {
        inputOrigin.current = "keyboard";
      }}
    >
      {showHeader && !editing && (title != null || canEdit) && (
        <PageHeader
          className={styles.header}
          title={title ?? text.title}
          description={description}
          actions={
            canEdit ? (
              <Button
                className={styles.editButton}
                ref={editButton}
                leadingIcon={LayoutGrid}
                onClick={edit}
              >
                {text.edit}
              </Button>
            ) : undefined
          }
        />
      )}
      {editing && (
        <div className={styles.editBar}>
          <div className={styles.editCopy}>
            <h1>{text.editing}</h1>
            <p>{text.editHint}</p>
          </div>
          <div className={styles.actions}>
            {renderGallery && canShowGallery && (
              <Button
                ref={addButton}
                data-grid-add=""
                variant="ghost"
                leadingIcon={Plus}
                disabled={saving}
                aria-expanded={galleryOpen}
                aria-controls={galleryOpen ? `${id}-gallery` : undefined}
                onClick={() => {
                  if (!canUpdateLayout()) return;
                  if (galleryOpen) closeGallery();
                  else {
                    focusAfter.current = "gallery";
                    setGalleryState("open");
                  }
                }}
              >
                {text.addWidget}
              </Button>
            )}
            {template && (
              <Popover>
                <PopoverTrigger
                  render={
                    <Button
                      variant="ghost"
                      leadingIcon={RotateCcw}
                      disabled={!changes || saving}
                    >
                      {text.resetToTemplate}
                    </Button>
                  }
                />
                <PopoverContent
                  align="end"
                  className={styles.resetPopover}
                  initialFocus="[data-grid-reset-cancel]"
                >
                  <div>
                    <PopoverTitle render={<strong />}>
                      {text.resetTitle(template.name)}
                    </PopoverTitle>{" "}
                    <PopoverDescription render={<span />}>
                      {text.resetDescription(changes)}
                    </PopoverDescription>
                  </div>
                  <div className={styles.resetActions}>
                    <PopoverClose
                      render={<Button size="sm" data-grid-reset-cancel="" />}
                    >
                      {text.cancel}
                    </PopoverClose>
                    <PopoverClose
                      render={
                        <Button
                          size="sm"
                          variant="primary"
                          onClick={() => {
                            applyTemplate(template.id);
                          }}
                        />
                      }
                    >
                      {text.reset}
                    </PopoverClose>
                  </div>
                </PopoverContent>
              </Popover>
            )}
            <Button
              disabled={saving}
              onClick={() => {
                if (!canUpdateLayout()) return;
                exit();
                say(t("ui.widgetPatterns.widgetGrid.changesDiscarded"));
              }}
            >
              {text.cancel}
            </Button>
            <Button
              ref={saveButton}
              data-grid-save=""
              variant="primary"
              disabled={saving && Boolean(conflict)}
              loading={saving && !conflict}
              onClick={() => void save()}
            >
              {text.save}
            </Button>
          </div>
          {conflict && (
            <div className={styles.conflict}>
              {conflict.avatar}
              <p className={styles.conflictMessage} role="alert">
                <strong>{conflict.message}</strong>
              </p>
              <Button size="sm" disabled={saving} onClick={useLatest}>
                {conflict.seeLabel}
              </Button>
              <Button
                ref={overwriteButton}
                size="sm"
                variant="primary"
                loading={saving}
                onClick={() => void save(conflict)}
              >
                {text.saveMine}
              </Button>
            </div>
          )}
          {saveError && (
            <p role="alert" className={styles.saveError}>
              {saveError}
            </p>
          )}
        </div>
      )}
      <div className={styles.body} data-gallery={galleryOpen || undefined}>
        {editing && (
          <aside aria-label={text.phonePreview} className={styles.preview}>
            <p>
              <Icon icon={Smartphone} className={styles.previewIcon} />
              {text.phonePreview}
            </p>
            <div className={styles.previewDevice}>
              <span className={styles.previewSpeaker} aria-hidden="true" />
              <ol className={styles.previewList}>
                {visible.map((item) => (
                  <li
                    key={item.key}
                    data-grid-motion=""
                    data-active={reorder.lifted === item.key || undefined}
                  >
                    {titleOf(item)}
                  </li>
                ))}
              </ol>
            </div>
          </aside>
        )}
        <div
          className={styles.grid}
          style={{ "--columns": phone ? 1 : columns } as CSSProperties}
          data-single-column={phone || columns === 1 || undefined}
          ref={grid}
          tabIndex={-1}
          onPointerMove={(event) => {
            if (editing && canUpdateLayout()) reorder.movePointer(event);
          }}
          onPointerUp={(event) => {
            if (editing && canUpdateLayout()) reorder.endPointer(event, true);
          }}
          onPointerCancel={(event) => {
            if (editing && canUpdateLayout()) reorder.endPointer(event, false);
          }}
          onLostPointerCapture={(event) => {
            if (editing && canUpdateLayout()) reorder.endPointer(event, false);
          }}
        >
          {displayed.map((item, index) => renderWidget(item, index))}
          {editing &&
            columns === 3 &&
            gaps.map((gap) => (
              <div
                aria-hidden="true"
                className={styles.gap}
                key={gap.row}
                style={position(gap)}
              >
                {text.room(gap.span === 1 ? "S" : "M")}
              </div>
            ))}
        </div>
        {editing && galleryState !== "unopened" && renderGallery && (
          <aside
            id={`${id}-gallery`}
            ref={gallery}
            tabIndex={-1}
            hidden={!galleryOpen}
            aria-label={text.gallery}
            className={styles.gallery}
          >
            <GallerySlot
              render={renderGallery}
              value={current}
              addedKeys={added}
              add={add}
              remove={(key) => {
                if (galleryEpoch === transaction.current) remove(key, false);
              }}
              applyTemplate={applyTemplate}
              close={closeGallery}
            />
          </aside>
        )}
      </div>
      <VisuallyHidden id={`${id}-reorder`}>
        {t("ui.widgetPatterns.widgetGrid.reorderInstructions")}
      </VisuallyHidden>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      <ToastRegion
        className={styles.toastRegion}
        toaster={toaster}
        maxVisible={1}
      >
        {(notification, item) =>
          feedback?.renderToast?.(notification, item) ??
          renderWidgetGridFeedback(notification, item) ?? (
            <Toast>
              <ToastTitle />
              <ToastAction />
              <ToastProgress />
            </Toast>
          )
        }
      </ToastRegion>
    </div>
  );
}

"use client";

import { useTranslations } from "#translator";
import {
  ArrowLeft,
  ChevronDown,
  ChevronUp,
  GripVertical,
  X,
} from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { FullScreenView } from "../full-screen-view";
import { useColumnWidgetReorder } from "./column-reorder";
import { widgetGridLabels } from "./labels";
import { moveWidget } from "./layout";
import { WidgetGridControls } from "./widget-grid-controls";
import css from "./widget-phone-editor.module.css";

type Size = "S" | "M" | "L";

type PendingFocus =
  | { kind: "move"; id: string; action: "up" | "down" }
  | { kind: "remove"; id: string }
  | { kind: "add" };

export type WidgetPhoneEditorProps<
  T extends {
    id: string;
    kind: string;
    size: Size;
    scope?: readonly string[];
  },
> = {
  title: string;
  items: readonly T[];
  name: (kind: string, id: string) => string;
  sizes?: readonly Size[] | ((item: T) => readonly Size[] | undefined);
  removable: boolean | ((item: T) => boolean);
  spacesFor?: (item: T) => readonly { id: string; label: string }[];
  tools?: ReactNode;
  notices?: ReactNode;
  after?: ReactNode;
  onItemsChange: (items: T[]) => void;
  onSave: () => void;
  onCancel: () => void;
  saving?: boolean;
  saveDisabled?: boolean;
  addRef?: RefObject<HTMLButtonElement | null>;
  saveRef?: RefObject<HTMLButtonElement | null>;
};

export function WidgetPhoneEditor<
  T extends {
    id: string;
    kind: string;
    size: Size;
    scope?: readonly string[];
  },
>({
  title,
  items,
  name,
  sizes,
  removable,
  spacesFor,
  tools,
  notices,
  after,
  onItemsChange,
  onSave,
  onCancel,
  saving,
  saveDisabled,
  addRef,
  saveRef,
}: WidgetPhoneEditorProps<T>) {
  const t = useTranslations();
  const labels = widgetGridLabels(t, "overview");
  const instructions = useId();
  const [announcement, say] = useState("");
  const ownSave = useRef<HTMLButtonElement>(null);
  const save = saveRef ?? ownSave;
  const focusNext = useRef<PendingFocus | null>(null);
  const {
    root,
    line,
    lift,
    startPointer,
    movePointer,
    endPointer,
    keyboard,
    cancelKeyboard,
  } = useColumnWidgetReorder({
    items,
    update: onItemsChange,
    title: name,
    say,
    saveRef: save,
  });

  useLayoutEffect(() => {
    const pending = focusNext.current;
    if (!pending) return;
    focusNext.current = null;
    if (pending.kind === "add") {
      (addRef?.current ?? save.current)?.focus({ preventScroll: true });
      return;
    }
    const row = root.current?.querySelector<HTMLElement>(
      `[data-column-item="${CSS.escape(pending.id)}"]`,
    );
    const button =
      pending.kind === "remove"
        ? (row?.querySelector<HTMLButtonElement>(
            "[data-phone-remove]:not(:disabled)",
          ) ??
          row?.querySelector<HTMLButtonElement>(
            "[data-column-grip]:not(:disabled), button:not(:disabled)",
          ))
        : row?.querySelector<HTMLButtonElement>(
            `[data-phone-move="${pending.action}"]:not(:disabled)`,
          );
    button?.focus({ preventScroll: true });
  }, [items, root, addRef, save]);

  function moveBy(item: T, index: number, direction: -1 | 1) {
    const target = index + direction;
    if (target < 0 || target >= items.length) return;
    const widget = name(item.kind, item.id);
    const becameDisabled =
      direction === -1 ? target === 0 : target === items.length - 1;
    focusNext.current = {
      kind: "move",
      id: item.id,
      action:
        direction === -1
          ? becameDisabled
            ? "down"
            : "up"
          : becameDisabled
            ? "up"
            : "down",
    };
    onItemsChange(moveWidget(items, index, target));
    say(labels.movedTo(widget, target + 1, items.length));
  }

  function remove(item: T, index: number) {
    const widget = name(item.kind, item.id);
    const next = items[index + 1];
    focusNext.current = next
      ? { kind: "remove", id: next.id }
      : { kind: "add" };
    onItemsChange(items.filter((other) => other.id !== item.id));
    say(labels.removed(widget, true));
  }

  return (
    <FullScreenView
      active
      title={title}
      closeAction={
        <IconButton
          icon={ArrowLeft}
          label={t("ui.widgetPatterns.widgetGrid.back")}
          size="touch"
          disabled={saving}
          onClick={onCancel}
        />
      }
      actionLayout="stack"
      actions={
        <>
          <Button
            variant="primary"
            size="touch"
            ref={save}
            loading={saving}
            disabled={saveDisabled}
            focusableWhenDisabled={saveDisabled}
            onClick={onSave}
          >
            {labels.save}
          </Button>
          <Button
            variant="secondary"
            size="touch"
            disabled={saving}
            onClick={onCancel}
          >
            {labels.cancel}
          </Button>
        </>
      }
    >
      {tools && <div className={css.tools}>{tools}</div>}
      {notices && <div className={css.notices}>{notices}</div>}
      <div
        ref={root}
        className={css.board}
        inert={saving}
        onPointerMove={movePointer}
        onPointerUp={(event) => {
          endPointer(event, true);
        }}
        onPointerCancel={(event) => {
          endPointer(event, false);
        }}
        onLostPointerCapture={(event) => {
          endPointer(event, false);
        }}
      >
        {items.length === 0 ? (
          <p className={css.empty}>
            {t("ui.widgetPatterns.widgetGrid.noWidgets")}
          </p>
        ) : (
          <div
            role="list"
            aria-label={t("ui.widgetPatterns.widgetGrid.widgets")}
            className={css.list}
          >
            {items.map((item, index) => {
              const active = lift?.id === item.id;
              const widget = name(item.kind, item.id);
              const itemSizes =
                typeof sizes === "function" ? sizes(item) : sizes;
              const itemRemovable =
                typeof removable === "function" ? removable(item) : removable;
              const hasSizes = !!itemSizes && itemSizes.length > 0;
              const oneLine = !hasSizes;
              const moves = (
                <div className={css.moves} data-phone-moves="">
                  <IconButton
                    icon={ChevronUp}
                    label={labels.moveUp(widget)}
                    size="touch"
                    data-phone-move="up"
                    disabled={active || items.length < 2 || index === 0}
                    onClick={() => {
                      moveBy(item, index, -1);
                    }}
                  />
                  <IconButton
                    icon={ChevronDown}
                    label={labels.moveDown(widget)}
                    size="touch"
                    data-phone-move="down"
                    disabled={
                      active || items.length < 2 || index === items.length - 1
                    }
                    onClick={() => {
                      moveBy(item, index, 1);
                    }}
                  />
                </div>
              );
              return (
                <div
                  key={item.id}
                  role="listitem"
                  className={css.row}
                  data-column-item={item.id}
                  data-lifted={active || undefined}
                  data-one-line={oneLine || undefined}
                >
                  <div data-column-surface="" className={css.surface}>
                    <div className={css.head}>
                      <IconButton
                        icon={GripVertical}
                        label={labels.move(widget)}
                        size="touch"
                        className={css.grip}
                        data-column-grip=""
                        disabled={items.length < 2}
                        aria-describedby={instructions}
                        aria-pressed={active}
                        onPointerDown={(event) => {
                          startPointer(event, item);
                        }}
                        onKeyDown={(event) => {
                          keyboard(event, item);
                        }}
                        onBlur={() => {
                          cancelKeyboard(item.id);
                        }}
                      />
                      <span className={css.name}>{widget}</span>
                      {oneLine && moves}
                      {itemRemovable && (
                        <IconButton
                          icon={X}
                          label={labels.remove(widget)}
                          size="touch"
                          className={css.remove}
                          data-phone-remove=""
                          disabled={active}
                          onClick={() => {
                            remove(item, index);
                          }}
                        />
                      )}
                    </div>
                    {!oneLine && (
                      <div className={css.controls}>
                        <WidgetGridControls
                          phone
                          item={{
                            key: item.id,
                            id: item.kind,
                            size: item.size,
                            scope: item.scope,
                          }}
                          title={widget}
                          labels={labels}
                          allowedSizes={itemSizes}
                          spaces={spacesFor?.(item) ?? []}
                          disabled={active}
                          onResize={(size) => {
                            onItemsChange(
                              items.map((other) =>
                                other.id === item.id
                                  ? { ...other, size }
                                  : other,
                              ),
                            );
                          }}
                          onScope={(scope) => {
                            onItemsChange(
                              items.map((other) =>
                                other.id === item.id
                                  ? { ...other, scope }
                                  : other,
                              ),
                            );
                          }}
                        />
                        {moves}
                      </div>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
        <span
          ref={line}
          className={css.dropLine}
          hidden={!lift}
          aria-hidden="true"
        />
      </div>
      <VisuallyHidden id={instructions}>
        {t("ui.widgetPatterns.widgetGrid.phoneInstructions")}
      </VisuallyHidden>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      {after && <div className={css.after}>{after}</div>}
    </FullScreenView>
  );
}

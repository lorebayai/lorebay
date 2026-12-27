"use client";

import { useTranslations } from "#translator";
import { GripVertical, LayoutGrid, Plus, RotateCcw } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { Button } from "../../primitives/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../primitives/dialog";
import { IconButton } from "../../primitives/icon-button";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "../phone-sheet";
import { WidgetGridControls } from "./widget-grid-controls";
import { useColumnWidgetReorder } from "./column-reorder";
import { widgetGridLabels } from "./labels";
import { widgetSizes, type WidgetGridItem } from "./layout";
import { WidgetPhoneEditor } from "./widget-phone-editor";
import css from "./widget-page.module.css";

export type PageWidget = {
  id: string;
  kind: string;
  size: WidgetGridItem["size"];
};
export type WidgetControls = {
  sizes: readonly WidgetGridItem["size"][];
  removable: boolean;
};
type LayoutChooser = {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  content: ReactNode;
};
export type WidgetPageEdit = {
  afterToolbar?: ReactNode;
  items: readonly PageWidget[];
  onItemsChange: (items: PageWidget[]) => void;
  onCancel: () => void;
  onSave: () => void;
  onReset?: () => void;
  /** A save is on its way: Save and Save mine show it, Cancel waits and the draft takes no change. */
  saving?: boolean;
  saveDisabled?: boolean;
  gallery?: LayoutChooser;
  templates?: LayoutChooser;
  conflict?: {
    title: string;
    onDismiss: () => void;
    onUseLatest: () => void;
    onSaveMine: () => void;
  };
};
export type WidgetPageProps = {
  header: (editAction: ReactNode) => ReactNode;
  before?: ReactNode;
  items: readonly PageWidget[];
  name: (kind: string) => string;
  renderWidget: (item: PageWidget, editing: boolean) => ReactNode;
  onEdit?: () => void;
  editTrigger?: RefObject<HTMLButtonElement | null>;
  edit?: WidgetPageEdit;
  phone?: boolean;
  variant: "configurable" | "reorder-only";
  controls?: (item: PageWidget) => WidgetControls | undefined;
};

function Columns({
  items,
  name,
  renderWidget,
  edit,
  phone,
  variant,
  controls,
  saveRef,
}: Pick<
  WidgetPageProps,
  "items" | "name" | "renderWidget" | "edit" | "phone" | "variant" | "controls"
> & { saveRef: RefObject<HTMLButtonElement | null> }) {
  const instructions = useId();
  const [announcement, say] = useState("");
  const {
    root,
    line,
    lift,
    startPointer,
    movePointer,
    endPointer,
    keyboard,
    cancelKeyboard,
    recoverFocus,
  } = useColumnWidgetReorder({
    items,
    title: name,
    update: (items) => edit?.onItemsChange(items),
    say,
    saveRef,
  });
  const t = useTranslations();
  const labels = widgetGridLabels(t, "overview");
  const arranged =
    variant === "configurable" && items.every(({ size }) => size === "M");
  const canStack = !edit && !phone && arranged;
  useLayoutEffect(() => {
    const grid = root.current;
    if (!canStack || !grid || items.length < 3) return;
    const tiles = Array.from(
      grid.querySelectorAll<HTMLElement>(":scope > [data-column-item]"),
    );
    const measure = () => {
      const style = getComputedStyle(grid);
      const stacked = style.gridTemplateColumns.split(" ").length === 2;
      if (stacked) {
        const gap = Number.parseFloat(style.rowGap);
        const offsets: [number, number] = [0, 0];
        const positions = tiles.map((tile, index) => {
          const column = index % 2 === 0 ? 0 : 1;
          const start = offsets[column];
          offsets[column] += tile.getBoundingClientRect().height + gap;
          return { tile, offset: `${String(start)}px` };
        });
        for (const { tile, offset } of positions) {
          if (tile.style.getPropertyValue("--widget-stack-offset") !== offset)
            tile.style.setProperty("--widget-stack-offset", offset);
        }
      }
      grid.toggleAttribute("data-stacked", stacked);
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(grid);
    for (const tile of tiles) observer.observe(tile, { box: "border-box" });
    window.addEventListener("resize", measure);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", measure);
      grid.removeAttribute("data-stacked");
      for (const tile of tiles)
        tile.style.removeProperty("--widget-stack-offset");
    };
  }, [canStack, items, root]);
  return (
    <div
      className={css.grid}
      data-layout={phone ? "phone" : arranged ? "columns" : "rows"}
      ref={root}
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
      {items.map((item) => {
        const active = lift?.id === item.id;
        const itemControls =
          controls?.(item) ??
          (variant === "configurable"
            ? { sizes: widgetSizes, removable: true }
            : undefined);
        return (
          <div
            className={css.widget}
            key={item.id}
            data-size={item.size}
            data-column-item={item.id}
            data-lifted={active || undefined}
          >
            <div data-column-surface="" className={css.cell}>
              {edit && (
                <div className={css.controls}>
                  <IconButton
                    icon={GripVertical}
                    label={labels.move(name(item.kind))}
                    data-column-grip=""
                    className={css.grip}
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
                  {itemControls && (
                    <WidgetGridControls
                      variant="columns"
                      item={{ key: item.id, id: item.kind, size: item.size }}
                      title={name(item.kind)}
                      labels={labels}
                      allowedSizes={itemControls.sizes}
                      spaces={[]}
                      disabled={active}
                      onResize={(size) => {
                        edit.onItemsChange(
                          edit.items.map((other) =>
                            other.id === item.id ? { ...other, size } : other,
                          ),
                        );
                      }}
                      onScope={() => {}}
                      onRemove={
                        itemControls.removable
                          ? () => {
                              const index = edit.items.indexOf(item);
                              recoverFocus(
                                (edit.items[index + 1] ?? edit.items[index - 1])
                                  ?.id ?? "",
                              );
                              edit.onItemsChange(
                                edit.items.filter(
                                  (other) => other.id !== item.id,
                                ),
                              );
                            }
                          : undefined
                      }
                    />
                  )}
                </div>
              )}
              <div inert={!!edit}>{renderWidget(item, !!edit)}</div>
            </div>
          </div>
        );
      })}
      <span
        ref={line}
        className={css.dropLine}
        hidden={!lift}
        aria-hidden="true"
      />
      {edit && (
        <VisuallyHidden id={instructions}>
          {t("ui.widgetPatterns.widgetGrid.columnInstructions")}
        </VisuallyHidden>
      )}
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}

export function WidgetPage({
  header,
  before,
  items,
  name,
  renderWidget,
  onEdit,
  editTrigger,
  edit,
  phone,
  variant,
  controls,
}: WidgetPageProps) {
  const trigger = useRef<HTMLButtonElement>(null);
  const addTrigger = useRef<HTMLButtonElement>(null);
  const templateTrigger = useRef<HTMLButtonElement>(null);
  const saveTrigger = useRef<HTMLButtonElement>(null);
  const editing = edit;
  const current = editing?.items ?? items;
  const gallery = editing?.gallery;
  const templates = editing?.templates;
  const conflict = editing?.conflict;
  const t = useTranslations();
  const labels = widgetGridLabels(t, "overview");
  const chooser = gallery?.open
    ? {
        ...gallery,
        title: labels.gallery,
        close: t("ui.widgetPatterns.widgetGrid.closeGallery"),
      }
    : templates?.open
      ? {
          ...templates,
          title: t("ui.widgetPatterns.widgetGrid.templates"),
          close: t("ui.widgetPatterns.widgetGrid.closeTemplates"),
        }
      : undefined;
  const saving = useRef(false);
  const isEditing = editing !== undefined;
  useEffect(() => {
    if (saving.current && !isEditing) {
      saving.current = false;
      requestAnimationFrame(() =>
        (editTrigger?.current ?? trigger.current)?.focus({
          preventScroll: true,
        }),
      );
    }
  }, [isEditing, editTrigger]);
  function returnFocus() {
    requestAnimationFrame(() =>
      (editTrigger?.current ?? trigger.current)?.focus({ preventScroll: true }),
    );
  }
  return (
    <div
      className={css.page}
      data-variant={variant}
      data-phone={phone || undefined}
    >
      {header(
        onEdit && !editing && (
          <Button
            variant="ghost"
            leadingIcon={LayoutGrid}
            size="page-action"
            ref={trigger}
            onClick={onEdit}
          >
            {labels.edit}
          </Button>
        ),
      )}
      {before}
      {editing && !phone && (
        <div className={css.toolbar}>
          <h2>{labels.edit}</h2>
          <div className={css.actions}>
            {templates && (
              <Button
                variant="ghost"
                size="page-action"
                leadingIcon={LayoutGrid}
                aria-haspopup="dialog"
                ref={templateTrigger}
                inert={editing.saving}
                onClick={() => {
                  templates.onOpenChange(true);
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.templates")}
              </Button>
            )}
            {editing.onReset && (
              <Button
                variant="ghost"
                size="page-action"
                leadingIcon={RotateCcw}
                inert={editing.saving}
                onClick={editing.onReset}
              >
                {labels.resetToTemplate}
              </Button>
            )}
            {gallery && (
              <Button
                variant="ghost"
                size="page-action"
                leadingIcon={Plus}
                aria-haspopup="dialog"
                ref={addTrigger}
                inert={editing.saving}
                onClick={() => {
                  gallery.onOpenChange(true);
                }}
              >
                {labels.addWidget}
              </Button>
            )}
            <Button
              variant="ghost"
              size="page-action"
              disabled={editing.saving}
              onClick={() => {
                editing.onCancel();
                returnFocus();
              }}
            >
              {labels.cancel}
            </Button>
            <Button
              variant="primary"
              size="page-action"
              ref={saveTrigger}
              loading={editing.saving}
              disabled={editing.saveDisabled}
              focusableWhenDisabled={editing.saveDisabled}
              onClick={() => {
                saving.current = true;
                editing.onSave();
              }}
            >
              {labels.save}
            </Button>
          </div>
        </div>
      )}
      {editing && !phone && editing.afterToolbar}
      <div
        className={css.work}
        data-editing={editing && !phone ? "" : undefined}
        inert={editing && (phone || editing.saving) ? true : undefined}
      >
        <Columns
          items={current}
          name={name}
          renderWidget={renderWidget}
          edit={phone ? undefined : editing}
          phone={phone}
          variant={variant}
          controls={controls}
          saveRef={saveTrigger}
        />
        {editing && !phone && (
          <aside
            className={css.phoneOrder}
            aria-label={t("ui.widgetPatterns.widgetGrid.phoneOrder")}
          >
            <h3>{t("ui.widgetPatterns.widgetGrid.onAPhone")}</h3>
            <ol>
              {current.map((item) => (
                <li key={item.id}>{name(item.kind)}</li>
              ))}
            </ol>
          </aside>
        )}
      </div>
      {phone && editing && (
        <WidgetPhoneEditor
          title={labels.edit}
          items={current}
          name={name}
          sizes={(item) =>
            controls?.(item)?.sizes ??
            (variant === "configurable" ? widgetSizes : undefined)
          }
          removable={(item) =>
            controls?.(item)?.removable ?? variant === "configurable"
          }
          tools={
            <>
              {templates && (
                <Button
                  variant="ghost"
                  size="touch"
                  leadingIcon={LayoutGrid}
                  aria-haspopup="dialog"
                  ref={templateTrigger}
                  inert={editing.saving}
                  onClick={() => {
                    templates.onOpenChange(true);
                  }}
                >
                  {t("ui.widgetPatterns.widgetGrid.templates")}
                </Button>
              )}
              {editing.onReset && (
                <Button
                  variant="ghost"
                  size="touch"
                  leadingIcon={RotateCcw}
                  inert={editing.saving}
                  onClick={editing.onReset}
                >
                  {labels.resetToTemplate}
                </Button>
              )}
              {gallery && (
                <Button
                  variant="ghost"
                  size="touch"
                  leadingIcon={Plus}
                  aria-haspopup="dialog"
                  ref={addTrigger}
                  inert={editing.saving}
                  onClick={() => {
                    gallery.onOpenChange(true);
                  }}
                >
                  {labels.addWidget}
                </Button>
              )}
              {editing.afterToolbar}
            </>
          }
          saving={editing.saving}
          saveDisabled={editing.saveDisabled}
          onItemsChange={editing.onItemsChange}
          onSave={() => {
            saving.current = true;
            editing.onSave();
          }}
          onCancel={() => {
            editing.onCancel();
            returnFocus();
          }}
          addRef={addTrigger}
          saveRef={saveTrigger}
        />
      )}
      {chooser && phone && (
        <PhoneSheet open onOpenChange={chooser.onOpenChange}>
          <PhoneSheetContent
            title={chooser.title}
            finalFocus={() =>
              gallery?.open ? addTrigger.current : templateTrigger.current
            }
          >
            <div className={css.chooserBody}>
              <div className={css.chooserScroll}>{chooser.content}</div>
              <PhoneSheetAction variant="primary">
                {t("ui.widgetPatterns.widgetGrid.done")}
              </PhoneSheetAction>
            </div>
          </PhoneSheetContent>
        </PhoneSheet>
      )}
      {chooser && !phone && (
        <Dialog open onOpenChange={chooser.onOpenChange}>
          <DialogBackdrop />
          <DialogContent
            className={css.chooser}
            initialFocus="content"
            finalFocus={() =>
              gallery?.open ? addTrigger.current : templateTrigger.current
            }
          >
            <DialogHeader>
              <DialogTitle>{chooser.title}</DialogTitle>
              <DialogClose aria-label={chooser.close} />
            </DialogHeader>
            {chooser.content}
          </DialogContent>
        </Dialog>
      )}
      {conflict && (
        <Dialog
          open
          presentation={phone ? "dialog" : undefined}
          onOpenChange={(open) => {
            if (!open) conflict.onDismiss();
          }}
        >
          <DialogBackdrop />
          <DialogContent
            className={css.conflict}
            layout={phone ? "full" : undefined}
            initialFocus="content"
            finalFocus={() => saveTrigger.current ?? trigger.current}
          >
            <DialogHeader>
              <DialogTitle>{conflict.title}</DialogTitle>
              <DialogClose disabled={editing.saving} />
              <DialogDescription>
                {t("ui.widgetPatterns.widgetGrid.conflictDescription")}
              </DialogDescription>
            </DialogHeader>
            <DialogFooter>
              <Button
                size="page-action"
                disabled={editing.saving}
                onClick={() => {
                  conflict.onUseLatest();
                  returnFocus();
                }}
              >
                {t("ui.widgetPatterns.widgetGrid.seeTheirs")}
              </Button>
              <Button
                size="page-action"
                variant="primary"
                loading={editing.saving}
                onClick={() => {
                  conflict.onSaveMine();
                  returnFocus();
                }}
              >
                {labels.saveMine}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
    </div>
  );
}

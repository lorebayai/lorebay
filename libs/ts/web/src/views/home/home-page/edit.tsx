import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { Button } from "@lorebay/ui/button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerClose,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { IconButton } from "@lorebay/ui/icon-button";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import { WidgetGalleryCard } from "@lorebay/ui/widget-gallery";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@lorebay/ui/select";
import { SortableList } from "@lorebay/ui/sortable-list";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useColumnWidgetReorder,
  WidgetGridControls,
  WidgetPhoneEditor,
  widgetGridLabels,
} from "@lorebay/ui/widget-grid";
import { GripVertical, LayoutGrid, Plus, RotateCcw } from "lucide-react";
import { useId, useRef, useState, type ReactNode } from "react";
import css from "./edit.module.css";
import { balance, widgetLanes } from "./layout";
import { homeWidgetLimit, type HomeEdit } from "./model";
import {
  groupName,
  groupQuestion,
  takesSpaces,
  type WidgetGroup,
} from "./catalog";

type Size = "S" | "M" | "L";
export type LayoutItem = {
  id: string;
  kind: string;
  size: Size;
  space?: string;
  scope?: readonly string[];
  /** Space the widget was added from. Editing filters leaves its subject in place. */
  subjectSpaceId?: string;
};
export type TemplateOption = {
  id: string;
  name: string;
  job: string;
  items: readonly LayoutItem[];
};
export type GalleryOption = {
  kind: string;
  title: string;
  group: WidgetGroup;
  description: string;
};

type Space = { id: string; name: string };
type Panel = "gallery" | "templates";
const sizes = ["S", "M", "L"] as const;

function useHomeLabels() {
  return widgetGridLabels(useTranslations(), "home");
}

export function EditBar({
  layoutChanged,
  error,
  onSave,
  onCancel,
  onReset,
  onTemplates,
  onGallery,
}: {
  layoutChanged?: boolean;
  /** Why the last save didn't land. */
  error?: string;
  onSave: () => void;
  onCancel: () => void;
  onReset: () => void;
  onTemplates: () => void;
  onGallery: () => void;
}) {
  const t = useTranslations();
  const labels = useHomeLabels();
  return (
    <div className={css.editBar} aria-label={labels.edit} role="region">
      <strong>{labels.editing}</strong>
      <div className={css.editTools}>
        <Button
          variant="ghost"
          leadingIcon={LayoutGrid}
          data-home-edit-target="templates"
          aria-haspopup="dialog"
          onClick={onTemplates}
        >
          {t("web.home.edit.templates")}
        </Button>
        <Button variant="ghost" leadingIcon={RotateCcw} onClick={onReset}>
          {labels.resetToTemplate}
        </Button>
        <Button
          variant="ghost"
          leadingIcon={Plus}
          data-home-edit-target="gallery"
          aria-haspopup="dialog"
          onClick={onGallery}
        >
          {labels.addWidget}
        </Button>
      </div>
      <div className={css.editCommit}>
        <Button onClick={onCancel}>{labels.cancel}</Button>
        <Button variant="primary" data-widget-save="" onClick={onSave}>
          {labels.save}
        </Button>
      </div>
      {error && (
        <Notice className={css.layoutConflict} tone="danger" role="alert">
          {error}
        </Notice>
      )}
      {layoutChanged && (
        <Notice className={css.layoutConflict} tone="warning" role="alert">
          {t("web.home.edit.layoutChanged")}
        </Notice>
      )}
    </div>
  );
}

export function EditablePins({
  pins,
  onReorder,
}: {
  pins: readonly { id: string; title: string }[];
  onReorder: (pinIds: readonly string[]) => void;
}) {
  const t = useTranslations();
  const pinZones = [
    {
      id: "home-pins",
      label: t("web.home.edit.pinnedItems"),
      emptyLabel: t("web.home.edit.nothingPinned"),
    },
  ];
  return (
    <SortableList
      label={t("web.home.edit.pinOrderLabel")}
      zoneHeadingLevel={2}
      zones={pinZones}
      items={pins.map(({ id, title }) => ({
        id,
        label: title,
        zone: "home-pins",
      }))}
      onReorder={(items) => {
        onReorder(items.map(({ id }) => id));
      }}
    />
  );
}

function Templates({
  templates,
  template,
  onTemplate,
  gallery,
  preview,
}: {
  templates: readonly TemplateOption[];
  template: string;
  onTemplate: (id: string) => void;
  gallery: readonly GalleryOption[];
  preview: (kind: string) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const titles = new Map(gallery.map(({ kind, title }) => [kind, title]));
  return (
    <div className={css.templates}>
      {templates.map(({ id, name, job, items }) => {
        const ordered = id === "balanced" ? balance(items) : items;
        const { columns, tracks } = widgetLanes(ordered, id);
        return (
          <Button
            key={id}
            variant="ghost"
            className={css.template}
            aria-pressed={id === template}
            aria-description={format.list(
              items.map(({ kind, size }) =>
                t("web.home.edit.templateItem", {
                  title: titles.get(kind) ?? kind,
                  size,
                }),
              ),
              "comma",
            )}
            onClick={() => {
              onTemplate(id);
            }}
          >
            <span className={css.templateTile}>
              <span
                className={css.miniature}
                aria-hidden="true"
                inert
                style={{ gridTemplateColumns: tracks }}
              >
                {columns.map((column, index) => (
                  <span className={css.miniatureLane} key={index}>
                    {column.slice(0, 2).map((item) => (
                      <span
                        className={css.miniatureCell}
                        key={item.id}
                        data-size={item.size}
                        data-template-picture={item.kind}
                      >
                        <span className={css.miniatureDrawing}>
                          {preview(item.kind)}
                        </span>
                      </span>
                    ))}
                  </span>
                ))}
              </span>
              <span className={css.templateCopy}>
                <b>{name}</b>
                <span>{job}</span>
                {id === template && (
                  <span className={css.inUse}>{t("web.home.edit.inUse")}</span>
                )}
              </span>
            </span>
          </Button>
        );
      })}
    </div>
  );
}

function Gallery({
  gallery,
  itemCount,
  onAdd,
  preview,
  spaces,
  homeUpkeep,
}: {
  gallery: readonly GalleryOption[];
  itemCount: number;
  onAdd: (kind: string, spaceId?: string) => boolean;
  preview: (kind: string, spaceId?: string) => ReactNode;
  spaces: readonly Space[];
  homeUpkeep?: ReactNode;
}) {
  const t = useTranslations();
  const labels = useHomeLabels();
  const id = useId();
  const limitId = useId();
  const groups = [...new Set(gallery.map(({ group }) => group))];
  const [selected, setSelected] = useState<WidgetGroup | undefined>(groups[0]);
  const group = selected && groups.includes(selected) ? selected : groups[0];
  const [added, setAdded] = useState<string[]>([]);
  const [selectedSpace, setSelectedSpace] = useState("");
  const spaceId = spaces.some(({ id }) => id === selectedSpace)
    ? selectedSpace
    : "";
  const choiceKey = (kind: string) => spaceId + ":" + kind;
  const atLimit = itemCount >= homeWidgetLimit;
  const [announcement, setAnnouncement] = useState("");
  const cards = gallery.filter((entry) => entry.group === group);
  if (!group) return null;

  function add({ kind, title }: GalleryOption) {
    if (atLimit || !onAdd(kind, spaceId || undefined)) return;
    setAdded((previous) => [...previous, choiceKey(kind)]);
    setAnnouncement(labels.added(title));
  }

  return (
    <>
      {atLimit && (
        <Notice className={css.limit} id={limitId} role="status">
          {t("web.home.edit.limitNotice", { limit: homeWidgetLimit })}
        </Notice>
      )}
      <div className={css.gallery} data-drawer-no-drag="">
        <div
          className={css.categories}
          role="group"
          aria-label={t("web.home.edit.widgetGroups")}
        >
          {groups.map((name) => (
            <Button
              key={name}
              variant="ghost"
              className={css.category}
              aria-pressed={group === name}
              onClick={() => {
                setSelected(name);
              }}
            >
              {groupName(t, name)}
            </Button>
          ))}
        </div>
        <section className={css.results} aria-labelledby={id}>
          <h3 id={id}>{groupQuestion(t, group)}</h3>
          {spaces.length > 0 && (
            <Select
              value={spaceId}
              onValueChange={(value) => {
                setSelectedSpace(value ?? "");
              }}
            >
              <SelectTrigger
                aria-label={t("web.home.edit.gallerySpace")}
                wrap
              />
              <SelectContent>
                <SelectItem value="">{t("web.home.edit.allSpaces")}</SelectItem>
                {spaces.map(({ id, name }) => (
                  <SelectItem key={id} value={id}>
                    {name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
          <div className={css.cards}>
            {cards.map((entry) => {
              const isAdded = !atLimit && added.includes(choiceKey(entry.kind));
              return (
                <WidgetGalleryCard
                  key={entry.kind}
                  title={entry.title}
                  description={entry.description}
                  preview={preview(entry.kind, spaceId || undefined)}
                  added={isAdded}
                  disabled={atLimit || isAdded}
                  describedBy={atLimit ? limitId : undefined}
                  addAriaLabel={t("web.home.edit.addTitle", {
                    title: entry.title,
                  })}
                  addedAriaLabel={t("web.home.edit.addedTitle", {
                    title: entry.title,
                  })}
                  onAdd={() => {
                    add(entry);
                  }}
                />
              );
            })}
            {group === "upkeep" && homeUpkeep}
          </div>
        </section>
      </div>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}

export function EditPanels({
  panel,
  onClose,
  templates,
  template,
  onTemplate,
  gallery,
  itemCount,
  onAdd,
  preview,
  spaces,
  homeUpkeep,
  phone,
}: {
  panel: Panel | null;
  onClose: () => void;
  templates: readonly TemplateOption[];
  template: string;
  onTemplate: (id: string) => void;
  gallery: readonly GalleryOption[];
  itemCount: number;
  onAdd: (kind: string, spaceId?: string) => boolean;
  preview: (kind: string, spaceId?: string) => ReactNode;
  spaces: readonly Space[];
  homeUpkeep?: ReactNode;
  phone?: boolean;
}) {
  const t = useTranslations();
  const labels = useHomeLabels();
  const [lastPanel, setLastPanel] = useState<Panel>(panel ?? "gallery");
  if (panel && panel !== lastPanel) setLastPanel(panel);
  const showGallery = lastPanel === "gallery";
  const close = useRef<HTMLButtonElement>(null);
  if (phone)
    return (
      <PhoneSheet
        open={panel !== null}
        onOpenChange={(open) => {
          if (!open) onClose();
        }}
      >
        <PhoneSheetContent
          title={showGallery ? labels.gallery : t("web.home.edit.templates")}
          finalFocus={() =>
            document.querySelector<HTMLElement>(
              `[data-home-edit-target="${lastPanel}"]`,
            )
          }
        >
          <div className={css.phonePanelLayout}>
            <div className={css.phonePanelBody}>
              {showGallery ? (
                <Gallery
                  gallery={gallery}
                  itemCount={itemCount}
                  onAdd={onAdd}
                  preview={preview}
                  spaces={spaces}
                  homeUpkeep={homeUpkeep}
                />
              ) : (
                <Templates
                  templates={templates}
                  template={template}
                  onTemplate={onTemplate}
                  gallery={gallery}
                  preview={preview}
                />
              )}
            </div>
            <PhoneSheetAction variant="primary">
              {t("web.home.edit.done")}
            </PhoneSheetAction>
          </div>
        </PhoneSheetContent>
      </PhoneSheet>
    );
  return (
    <Drawer
      side="end"
      open={panel !== null}
      modal={panel !== null}
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
    >
      <DrawerBackdrop />
      <DrawerContent
        className={css.panel}
        initialFocus={() => close.current}
        finalFocus={() =>
          document.querySelector<HTMLElement>(
            `[data-home-edit-target="${lastPanel}"]`,
          )
        }
      >
        <div className={css.panelHeader}>
          <DrawerTitle className={css.panelTitle}>
            {showGallery ? labels.gallery : t("web.home.edit.templates")}
          </DrawerTitle>
          <DrawerClose
            ref={close}
            className={css.close}
            aria-label={
              showGallery
                ? t("web.home.edit.closeGallery")
                : t("web.home.edit.closeTemplates")
            }
          />
        </div>
        <div className={css.panelBody}>
          {showGallery ? (
            <Gallery
              gallery={gallery}
              itemCount={itemCount}
              onAdd={onAdd}
              preview={preview}
              spaces={spaces}
              homeUpkeep={homeUpkeep}
            />
          ) : (
            <Templates
              templates={templates}
              template={template}
              onTemplate={onTemplate}
              gallery={gallery}
              preview={preview}
            />
          )}
        </div>
      </DrawerContent>
    </Drawer>
  );
}

/** Widget names, numbered where a kind repeats, so each control's name is its own. */
function numbered(
  t: Translate,
  format: ReturnType<typeof useFormats>,
  items: readonly LayoutItem[],
  title: (kind: string) => string,
) {
  return (kind: string, id: string) => {
    const same = items.filter((item) => item.kind === kind);
    if (same.length < 2) return title(kind);
    const position = same.findIndex((item) => item.id === id) + 1;
    return t("web.home.edit.numbered", {
      title: title(kind),
      position: format.number(position),
    });
  };
}

export function EditableWidgets({
  items,
  setItems,
  spaces,
  leftItems,
  title,
  render,
  arrange,
  projectColumns,
}: {
  items: readonly LayoutItem[];
  setItems: (items: LayoutItem[]) => void;
  spaces: readonly Space[];
  leftItems?: ReadonlySet<string>;
  title: (kind: string) => string;
  render: (item: LayoutItem) => ReactNode;
  projectColumns?: (
    items: readonly LayoutItem[],
  ) => readonly (readonly LayoutItem[])[];
  arrange?: (
    renderItem: (item: LayoutItem) => ReactNode,
    items: readonly LayoutItem[],
  ) => ReactNode;
}) {
  const t = useTranslations();
  const format = useFormats();
  const labels = useHomeLabels();
  const instructions = useId();
  const [announcement, say] = useState("");
  const named = numbered(t, format, items, title);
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
    update: setItems,
    title: named,
    say,
    projectColumns,
  });

  function renderItem(item: LayoutItem) {
    const name = named(item.kind, item.id);
    const active = lift?.id === item.id;
    const frozenSubject =
      !!item.subjectSpaceId ||
      !!leftItems?.has(item.id) ||
      !takesSpaces(item.kind);
    const patch = (changes: Partial<LayoutItem>) => {
      setItems(
        items.map((other) =>
          other.id === item.id ? { ...other, ...changes } : other,
        ),
      );
    };
    return (
      <div
        className={css.item}
        key={item.id}
        data-size={item.size}
        data-column-item={item.id}
        data-lifted={active || undefined}
        data-dragged={(active && lift.mode === "pointer") || undefined}
      >
        <div className={css.moveSurface} data-column-surface="">
          <div
            className={css.controls}
            aria-label={t("web.home.edit.editWidget", { name })}
            role="group"
          >
            <IconButton
              icon={GripVertical}
              label={labels.move(name)}
              className={css.grip}
              data-column-grip=""
              disabled={items.length < 2}
              aria-pressed={active}
              aria-describedby={instructions}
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
            <WidgetGridControls
              variant="columns"
              item={{
                key: item.id,
                id: item.kind,
                size: item.size,
                scope: frozenSubject
                  ? undefined
                  : (item.scope ?? (item.space ? [item.space] : [])),
              }}
              title={name}
              labels={labels}
              allowedSizes={sizes}
              spaces={
                frozenSubject
                  ? []
                  : spaces.map(({ id, name }) => ({ id, label: name }))
              }
              disabled={active}
              onResize={(size) => {
                patch({ size });
                say(t("web.home.edit.resized", { name, size }));
              }}
              onScope={(scope) => {
                patch({ scope, space: scope[0] });
              }}
              onRemove={() => {
                const index = items.indexOf(item);
                recoverFocus((items[index + 1] ?? items[index - 1])?.id ?? "");
                setItems(items.filter(({ id }) => id !== item.id));
                say(t("web.home.edit.removed", { name }));
              }}
            />
          </div>
          <div className={css.widgetContent} inert>
            {render(item)}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div
      ref={root}
      className={css.editBoard}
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
      {arrange ? (
        arrange(renderItem, items)
      ) : (
        <div className={css.grid}>{items.map(renderItem)}</div>
      )}
      <span
        ref={line}
        className={css.dropLine}
        aria-hidden="true"
        hidden={!lift}
      />
      <VisuallyHidden id={instructions}>
        {t("web.home.edit.moveInstructions")}
      </VisuallyHidden>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </div>
  );
}

export function PhoneEditLayout({
  editing,
  title,
  spaces,
  leftItems,
  pinned,
  pinsReleased,
  error,
  onItemsChange,
  onPinOrderChange,
  onSave,
  onCancel,
  onReset,
  onTemplates,
  onGallery,
}: {
  editing: HomeEdit;
  title: (kind: string) => string;
  spaces: readonly Space[];
  leftItems?: ReadonlySet<string>;
  pinned: readonly { id: string; title: string }[];
  pinsReleased: boolean;
  error?: string;
  onItemsChange: (items: LayoutItem[]) => void;
  onPinOrderChange: (pinIds: readonly string[]) => void;
  onSave: () => void;
  onCancel: () => void;
  onReset: () => void;
  onTemplates: () => void;
  onGallery: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const labels = useHomeLabels();
  const add = useRef<HTMLButtonElement>(null);
  const rows = editing.layout.items.map((item) => ({
    ...item,
    scope: item.scope ?? (item.space ? [item.space] : []),
  }));
  return (
    <WidgetPhoneEditor
      title={labels.editing}
      items={rows}
      name={numbered(t, format, rows, title)}
      sizes={sizes}
      removable
      spacesFor={(item) => {
        const frozenSubject =
          !!item.subjectSpaceId ||
          !!leftItems?.has(item.id) ||
          !takesSpaces(item.kind);
        return frozenSubject
          ? []
          : spaces.map(({ id, name }) => ({ id, label: name }));
      }}
      tools={
        <>
          <Button
            variant="ghost"
            size="touch"
            leadingIcon={LayoutGrid}
            data-home-edit-target="templates"
            aria-haspopup="dialog"
            onClick={onTemplates}
          >
            {t("web.home.edit.templates")}
          </Button>
          <Button
            variant="ghost"
            size="touch"
            leadingIcon={RotateCcw}
            onClick={onReset}
          >
            {labels.resetToTemplate}
          </Button>
          <Button
            variant="ghost"
            size="touch"
            leadingIcon={Plus}
            ref={add}
            data-home-edit-target="gallery"
            aria-haspopup="dialog"
            onClick={onGallery}
          >
            {labels.addWidget}
          </Button>
        </>
      }
      notices={
        <>
          {error && (
            <Notice className={css.layoutConflict} tone="danger" role="alert">
              {error}
            </Notice>
          )}
          {editing.layoutChanged && (
            <Notice className={css.layoutConflict} tone="warning" role="alert">
              {t("web.home.edit.layoutChanged")}
            </Notice>
          )}
        </>
      }
      after={
        pinsReleased && editing.onPinOrderChange ? (
          <EditablePins pins={pinned} onReorder={onPinOrderChange} />
        ) : undefined
      }
      onItemsChange={(next) => {
        onItemsChange(
          next.map((item) => ({
            ...item,
            space: item.scope.length ? item.scope[0] : undefined,
          })),
        );
      }}
      onSave={onSave}
      onCancel={onCancel}
      addRef={add}
    />
  );
}

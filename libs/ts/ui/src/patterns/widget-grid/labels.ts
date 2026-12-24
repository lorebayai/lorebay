import type { Translate } from "../../../messages";
import type { WidgetGridItem } from "./layout";

export interface WidgetGridLabels {
  title: string;
  edit: string;
  editing: string;
  editHint: string;
  addWidget: string;
  gallery: string;
  resetToTemplate: string;
  resetTitle: (template: string) => string;
  resetDescription: (changes: number) => string;
  reset: string;
  cancel: string;
  save: string;
  saveMine: string;
  saveFailed: string;
  /** Toast after a shared layout saves; Home layouts save without one. */
  savedForEveryone: string;
  showingLatest: (author: string) => string;
  added: (widget: string) => string;
  removed: (widget: string, editing: boolean) => string;
  undo: string;
  removeFromBoard: string;
  newWidget: string;
  phonePreview: string;
  room: (size: Exclude<WidgetGridItem["size"], "L">) => string;
  move: (widget: string) => string;
  moveUp: (widget: string) => string;
  moveDown: (widget: string) => string;
  movedTo: (widget: string, position: number, count: number) => string;
  sizeOf: (widget: string) => string;
  sizes: Record<WidgetGridItem["size"], string>;
  allSpaces: string;
  /** A filter that names only spaces the reader can't choose here. */
  otherSpaces: string;
  spacesFor: (widget: string) => string;
  remove: (widget: string) => string;
}

export function widgetGridLabels(
  t: Translate,
  context: "home" | "overview",
  spaceName?: string,
): WidgetGridLabels {
  return {
    title: t("ui.patterns.widgetGrid.title", { context }),
    edit: t("ui.patterns.widgetGrid.edit"),
    editing: t("ui.patterns.widgetGrid.editing", { context }),
    editHint: t("ui.patterns.widgetGrid.editHint"),
    addWidget: t("ui.patterns.widgetGrid.addWidget"),
    gallery: t("ui.patterns.widgetGrid.gallery"),
    resetToTemplate: t("ui.patterns.widgetGrid.resetToTemplate"),
    resetTitle: (template) =>
      t("ui.patterns.widgetGrid.resetTitle", { context, template }),
    resetDescription: (changes) =>
      t("ui.patterns.widgetGrid.resetDescription", { changes }),
    reset: t("ui.patterns.widgetGrid.reset"),
    cancel: t("ui.patterns.widgetGrid.cancel"),
    save: t("ui.patterns.widgetGrid.save"),
    saveMine: t("ui.patterns.widgetGrid.saveMine"),
    saveFailed: t("ui.patterns.widgetGrid.saveFailed"),
    savedForEveryone:
      spaceName === undefined
        ? t("ui.patterns.widgetGrid.savedForEveryoneHere")
        : t("ui.patterns.widgetGrid.savedForEveryone", { space: spaceName }),
    showingLatest: (author) =>
      t("ui.patterns.widgetGrid.showingLatest", {
        name: author.split(" ")[0] ?? author,
      }),
    added: (widget) => t("ui.patterns.widgetGrid.added", { context, widget }),
    removed: (widget, editing) =>
      editing
        ? t("ui.patterns.widgetGrid.removed", { widget })
        : t("ui.patterns.widgetGrid.removedFrom", { context, widget }),
    undo: t("ui.patterns.widgetGrid.undo"),
    removeFromBoard: t("ui.patterns.widgetGrid.removeFromBoard", { context }),
    newWidget: t("ui.patterns.widgetGrid.newWidget"),
    phonePreview: t("ui.patterns.widgetGrid.phonePreview"),
    room: (size) => t("ui.patterns.widgetGrid.room", { size }),
    move: (widget) => t("ui.patterns.widgetGrid.move", { widget }),
    moveUp: (widget) => t("ui.patterns.widgetGrid.moveUp", { widget }),
    moveDown: (widget) => t("ui.patterns.widgetGrid.moveDown", { widget }),
    movedTo: (widget, position, count) =>
      t("ui.patterns.widgetGrid.movedTo", {
        widget,
        position: String(position),
        count: String(count),
      }),
    sizeOf: (widget) => t("ui.patterns.widgetGrid.sizeOf", { widget }),
    sizes: {
      S: t("ui.patterns.widgetGrid.sizeSmall"),
      M: t("ui.patterns.widgetGrid.sizeMedium"),
      L: t("ui.patterns.widgetGrid.sizeLarge"),
    },
    allSpaces: t("ui.patterns.widgetGrid.allSpaces"),
    otherSpaces: t("ui.patterns.widgetGrid.otherSpaces"),
    spacesFor: (widget) => t("ui.patterns.widgetGrid.spacesFor", { widget }),
    remove: (widget) => t("ui.patterns.widgetGrid.remove", { widget }),
  };
}

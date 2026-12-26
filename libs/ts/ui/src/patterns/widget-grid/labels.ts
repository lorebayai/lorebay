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
    title: t("ui.widgetPatterns.widgetGrid.title", { context }),
    edit: t("ui.widgetPatterns.widgetGrid.edit"),
    editing: t("ui.widgetPatterns.widgetGrid.editing", { context }),
    editHint: t("ui.widgetPatterns.widgetGrid.editHint"),
    addWidget: t("ui.widgetPatterns.widgetGrid.addWidget"),
    gallery: t("ui.widgetPatterns.widgetGrid.gallery"),
    resetToTemplate: t("ui.widgetPatterns.widgetGrid.resetToTemplate"),
    resetTitle: (template) =>
      t("ui.widgetPatterns.widgetGrid.resetTitle", { context, template }),
    resetDescription: (changes) =>
      t("ui.widgetPatterns.widgetGrid.resetDescription", { changes }),
    reset: t("ui.widgetPatterns.widgetGrid.reset"),
    cancel: t("ui.widgetPatterns.widgetGrid.cancel"),
    save: t("ui.widgetPatterns.widgetGrid.save"),
    saveMine: t("ui.widgetPatterns.widgetGrid.saveMine"),
    saveFailed: t("ui.widgetPatterns.widgetGrid.saveFailed"),
    savedForEveryone:
      spaceName === undefined
        ? t("ui.widgetPatterns.widgetGrid.savedForEveryoneHere")
        : t("ui.widgetPatterns.widgetGrid.savedForEveryone", {
            space: spaceName,
          }),
    showingLatest: (author) =>
      t("ui.widgetPatterns.widgetGrid.showingLatest", {
        name: author.split(" ")[0] ?? author,
      }),
    added: (widget) =>
      t("ui.widgetPatterns.widgetGrid.added", { context, widget }),
    removed: (widget, editing) =>
      editing
        ? t("ui.widgetPatterns.widgetGrid.removed", { widget })
        : t("ui.widgetPatterns.widgetGrid.removedFrom", { context, widget }),
    undo: t("ui.widgetPatterns.widgetGrid.undo"),
    removeFromBoard: t("ui.widgetPatterns.widgetGrid.removeFromBoard", {
      context,
    }),
    newWidget: t("ui.widgetPatterns.widgetGrid.newWidget"),
    phonePreview: t("ui.widgetPatterns.widgetGrid.phonePreview"),
    room: (size) => t("ui.widgetPatterns.widgetGrid.room", { size }),
    move: (widget) => t("ui.widgetPatterns.widgetGrid.move", { widget }),
    moveUp: (widget) => t("ui.widgetPatterns.widgetGrid.moveUp", { widget }),
    moveDown: (widget) =>
      t("ui.widgetPatterns.widgetGrid.moveDown", { widget }),
    movedTo: (widget, position, count) =>
      t("ui.widgetPatterns.widgetGrid.movedTo", {
        widget,
        position: String(position),
        count: String(count),
      }),
    sizeOf: (widget) => t("ui.widgetPatterns.widgetGrid.sizeOf", { widget }),
    sizes: {
      S: t("ui.widgetPatterns.widgetGrid.sizeSmall"),
      M: t("ui.widgetPatterns.widgetGrid.sizeMedium"),
      L: t("ui.widgetPatterns.widgetGrid.sizeLarge"),
    },
    allSpaces: t("ui.widgetPatterns.widgetGrid.allSpaces"),
    otherSpaces: t("ui.widgetPatterns.widgetGrid.otherSpaces"),
    spacesFor: (widget) =>
      t("ui.widgetPatterns.widgetGrid.spacesFor", { widget }),
    remove: (widget) => t("ui.widgetPatterns.widgetGrid.remove", { widget }),
  };
}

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
  spacesFor: (widget: string) => string;
  remove: (widget: string) => string;
}

export function widgetGridLabels(
  context: "home" | "overview",
  spaceName = "this space",
): WidgetGridLabels {
  const board = context === "home" ? "Home" : "the Overview";
  return {
    title: context === "home" ? "Home" : "Overview",
    edit: "Edit layout",
    editing: context === "home" ? "Editing your Home" : "Editing the Overview",
    editHint: "Drag a handle, or press Space on it and use the arrow keys.",
    addWidget: "Add widget",
    gallery: "Add a widget",
    resetToTemplate: "Reset to template",
    resetTitle: (template) => `Reset ${board} to ${template}?`,
    resetDescription: (changes) =>
      `Your ${String(changes)} ${changes === 1 ? "change goes" : "changes go"} away.`,
    reset: "Reset",
    cancel: "Cancel",
    save: "Save",
    saveMine: "Save mine",
    saveFailed: "Couldn’t save the layout. Try again.",
    savedForEveryone: `Saved for everyone in ${spaceName}`,
    showingLatest: (author) =>
      `Showing ${author.split(" ")[0] ?? author}’s layout. Yours wasn’t saved.`,
    added: (widget) => `Added ${widget} to ${board}`,
    removed: (widget, editing) =>
      editing ? `Removed ${widget}` : `Removed ${widget} from ${board}`,
    undo: "Undo",
    removeFromBoard: `Remove from ${board}`,
    newWidget: "New",
    phonePreview: "On your phone",
    room: (size) => `Room for an ${size} widget`,
    move: (widget) => `Move ${widget}`,
    moveUp: (widget) => `Move ${widget} up`,
    moveDown: (widget) => `Move ${widget} down`,
    movedTo: (widget, position, count) =>
      `Moved ${widget} to position ${String(position)} of ${String(count)}.`,
    sizeOf: (widget) => `Size of ${widget}`,
    sizes: {
      S: "S, a third of a row",
      M: "M, two thirds of a row",
      L: "L, a full row",
    },
    allSpaces: "All spaces",
    spacesFor: (widget) => `Spaces for ${widget}`,
    remove: (widget) => `Remove ${widget}`,
  };
}

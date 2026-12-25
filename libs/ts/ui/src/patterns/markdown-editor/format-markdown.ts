import type { MarkdownEditorEntry } from "./entry-picker";

function insertText(field: HTMLTextAreaElement, text: string) {
  field.focus({ preventScroll: true });
  const { ownerDocument } = field;
  if (
    // eslint-disable-next-line @typescript-eslint/no-deprecated -- Native insertion preserves textarea undo.
    typeof ownerDocument.execCommand === "function" &&
    // eslint-disable-next-line @typescript-eslint/no-deprecated -- Native insertion preserves textarea undo.
    ownerDocument.execCommand("insertText", false, text)
  ) {
    return;
  }

  field.setRangeText(text, field.selectionStart, field.selectionEnd, "end");
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

export function formatLines(
  field: HTMLTextAreaElement | null,
  prefix: string,
  replacedPrefix: RegExp,
) {
  if (!field) return;
  const { value, selectionStart, selectionEnd } = field;
  const start =
    selectionStart === 0 ? 0 : value.lastIndexOf("\n", selectionStart - 1) + 1;
  const endsOnLineBreak =
    selectionEnd > selectionStart && value[selectionEnd - 1] === "\n";
  const nextBreak = value.indexOf("\n", selectionEnd - Number(endsOnLineBreak));
  const end = nextBreak === -1 ? value.length : nextBreak;
  const lines = value.slice(start, end).split("\n");
  const removing = lines.every((line) => line.startsWith(prefix));
  field.setSelectionRange(start, end);
  insertText(
    field,
    lines
      .map((line) =>
        removing
          ? line.slice(prefix.length)
          : prefix + line.replace(replacedPrefix, ""),
      )
      .join("\n"),
  );
}

export function formatBold(
  field: HTMLTextAreaElement | null,
  placeholder: string,
) {
  if (!field) return;
  const { value, selectionStart: start, selectionEnd: end } = field;
  const selected = value.slice(start, end);
  if (
    selected.length >= 4 &&
    selected.startsWith("**") &&
    selected.endsWith("**")
  ) {
    insertText(field, selected.slice(2, -2));
    field.setSelectionRange(start, end - 4);
  } else if (
    start >= 2 &&
    value.slice(start - 2, start) === "**" &&
    value.slice(end, end + 2) === "**"
  ) {
    field.setSelectionRange(start - 2, end + 2);
    insertText(field, selected);
    field.setSelectionRange(start - 2, end - 2);
  } else {
    const text = selected || placeholder;
    insertText(field, `**${text}**`);
    field.setSelectionRange(start + 2, start + 2 + text.length);
  }
}

export function insertEntryLink(
  field: HTMLTextAreaElement | null,
  [start, end]: [number, number],
  entry: MarkdownEditorEntry,
) {
  if (!field) return;
  field.setSelectionRange(start, end);
  const label = (field.value.slice(start, end).trim() || entry.name)
    .replaceAll(/\r?\n/g, " ")
    .replaceAll("[", "［")
    .replaceAll("]", "］");
  insertText(field, `[${label}](entry:${entry.slug})`);
}

const blockPrefixes = {
  heading: /^#{1,6} /,
  bulletedList: /^[-*] /,
  numberedList: /^\d+\. /,
  quote: /^> /,
};

const inlineSpans = {
  bold: /\*\*(?=\S)([^\n]+?)\*\*/g,
  italic: /(?<![\w*])_(?=\S)([^\n]+?)_(?!\w)/g,
  code: /`([^`\n]+)`/g,
  link: /\[([^\]\n]*)\]\([^)\n]*\)/g,
};

const inlineMarkers = { bold: "**", italic: "_", code: "`" };

type BlockFormat = keyof typeof blockPrefixes;
type InlineFormat = keyof typeof inlineSpans;
export type ToolbarFormat = BlockFormat | InlineFormat;

function isBlock(format: ToolbarFormat): format is BlockFormat {
  return Object.hasOwn(blockPrefixes, format);
}

function lineBounds(value: string, start: number, end: number) {
  const left = start === 0 ? 0 : value.lastIndexOf("\n", start - 1) + 1;
  const endsOnNewline = end > start && value[end - 1] === "\n";
  const nextBreak = value.indexOf("\n", end - Number(endsOnNewline));
  return [left, nextBreak === -1 ? value.length : nextBreak] as const;
}

function spanAt(
  value: string,
  format: InlineFormat,
  start: number,
  end: number,
) {
  const [left, right] = lineBounds(value, start, start);
  if (end > right) return;
  for (const match of value.slice(left, right).matchAll(inlineSpans[format])) {
    const from = left + match.index;
    const to = from + match[0].length;
    const inner = match[1] ?? "";
    if (
      start >= from &&
      end <= to &&
      !(start === end && (start === from || start === to))
    ) {
      return { from, to, inner, open: format === "bold" ? 2 : 1 };
    }
  }
}

export function isFormatPressed(
  field: HTMLTextAreaElement,
  format: ToolbarFormat,
) {
  const { value, selectionStart: start, selectionEnd: end } = field;
  if (!isBlock(format)) return !!spanAt(value, format, start, end);
  const [left, right] = lineBounds(value, start, start);
  return blockPrefixes[format].test(value.slice(left, right));
}

function replace(
  field: HTMLTextAreaElement,
  from: number,
  to: number,
  text: string,
  start: number,
  end: number,
) {
  const direction = field.selectionDirection;
  field.focus({ preventScroll: true });
  field.setSelectionRange(from, to);
  const document = field.ownerDocument;
  const command = text ? "insertText" : "delete";
  // eslint-disable-next-line @typescript-eslint/no-deprecated -- Native editing commands preserve textarea undo.
  if (!document.execCommand(command, false, text)) {
    field.setRangeText(text, from, to);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  }
  field.setSelectionRange(start, end, direction);
}

function formatInline(
  field: HTMLTextAreaElement,
  format: InlineFormat,
  linkText: string,
) {
  const { value } = field;
  let { selectionStart: start, selectionEnd: end } = field;
  const existing = spanAt(value, format, start, end);
  if (existing) {
    const { from, to, inner, open } = existing;
    const limit = from + inner.length;
    const inContent = (position: number) =>
      Math.min(Math.max(position - open, from), limit);
    replace(field, from, to, inner, inContent(start), inContent(end));
    return;
  }

  if (start === end) {
    start -=
      value.slice(0, start).match(/[\p{L}\p{M}\p{N}$'’-]*$/u)?.[0].length ?? 0;
    end += value.slice(end).match(/^[\p{L}\p{M}\p{N}'’-]*/u)?.[0].length ?? 0;
  }
  const selection = value.slice(start, end);
  const text = selection.trim();
  start += selection.length - selection.trimStart().length;
  end = start + text.length;

  if (format === "link") {
    const label = text.replaceAll("\n", " ") || linkText;
    const address = "https://";
    const offset = text ? label.length + 3 : 1;
    const length = text ? address.length : label.length;
    replace(
      field,
      start,
      end,
      `[${label}](${address})`,
      start + offset,
      start + offset + length,
    );
    return;
  }
  const fenced = format === "code" && text.includes("\n");
  const lineBefore = fenced && start > 0 && value[start - 1] !== "\n";
  const lineAfter = fenced && end < value.length && value[end] !== "\n";
  const open = fenced
    ? `${lineBefore ? "\n" : ""}\`\`\`\n`
    : inlineMarkers[format];
  const close = fenced
    ? `\n\`\`\`${lineAfter ? "\n" : ""}`
    : inlineMarkers[format];
  replace(
    field,
    start,
    end,
    open + text + close,
    start + open.length,
    end + open.length,
  );
}

function formatBlock(field: HTMLTextAreaElement, format: BlockFormat) {
  const { value, selectionStart: start, selectionEnd: end } = field;
  const [from, to] = lineBounds(value, start, end);
  const lines = value.slice(from, to).split("\n");
  const nonempty = lines.filter((line) => line.trim());
  const removing =
    nonempty.length > 0 &&
    nonempty.every((line) => blockPrefixes[format].test(line));
  let number = 0;
  const result = lines
    .map((line) => {
      if (!line.trim() && lines.length > 1) return line;
      if (removing) return line.replace(blockPrefixes[format], "");
      if (format === "quote") return `> ${line}`;
      const bare = line
        .replace(blockPrefixes.heading, "")
        .replace(blockPrefixes.bulletedList, "")
        .replace(blockPrefixes.numberedList, "");
      const prefix = {
        heading: "## ",
        bulletedList: "- ",
        numberedList: `${String(++number)}. `,
      }[format];
      return prefix + bare;
    })
    .join("\n");
  const shift = result.length - (to - from);
  const nextStart = lines.length > 1 ? from : Math.max(from, start + shift);
  const nextEnd =
    lines.length > 1 ? from + result.length : Math.max(from, end + shift);
  replace(field, from, to, result, nextStart, nextEnd);
}

/** `linkText` stands in for the link's label when nothing is selected. */
export function formatMarkdown(
  field: HTMLTextAreaElement,
  format: ToolbarFormat,
  linkText: string,
) {
  if (field.disabled || field.readOnly || field.hidden) return;
  if (isBlock(format)) formatBlock(field, format);
  else formatInline(field, format, linkText);
}

export function formatShortcut(event: KeyboardEvent) {
  if (
    event.isComposing ||
    !(event.metaKey || event.ctrlKey) ||
    event.altKey ||
    event.shiftKey
  )
    return;
  const key = event.key.toLowerCase();
  if (key === "b") return "bold";
  if (key === "i") return "italic";
}

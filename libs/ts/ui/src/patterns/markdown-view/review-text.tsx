import styles from "./markdown-view.module.css";

const unseen = /[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\p{Z}\u2800]/u
  .source;
// The reader ends a bare address before a closing `]`, so a literal code may arrive without it.
const escapes = new RegExp(`\\\\|\\[U\\+[\\dA-F]{4,6}\\]?|${unseen}`, "gu");
const invisible = new RegExp(`\\s|${unseen}`, "gu");

const codePoint = (value: string) =>
  `[U+${(value.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`;

/** What of the text draws something: two runs with the same answer look alike. */
export const drawnText = (text: string) => text.replace(invisible, "");

// The marks `renderMarkdownInline` consumes around other text.
const formatting =
  /`([^`]+)`|\*\*(.+?)\*\*|\*([^*\s](?:[^*]*[^*\s])?)\*|(?<!\w)_([^_\s](?:[^_]*[^_\s])?)_(?!\w)/g;

export function drawsNothing(text: string): boolean {
  // Each span is read by itself, as the renderer reads it: joined contents would lose their edges.
  return (
    !drawnText(text.replace(formatting, "")) &&
    [...text.matchAll(formatting)].every(([, ...held]) =>
      drawsNothing(held.join("")),
    )
  );
}

/** Prose keeps joiners, selectors and spaces as written; only direction controls read as codes. */
export const reviewProse = (text: string) =>
  text.replace(/\p{Bidi_Control}/gu, codePoint);

export function reviewText(
  text: string,
  escapeWhitespace = false,
  escapeLiterals = escapeWhitespace,
) {
  return text.replace(escapes, (value) =>
    value === "\\" || value.startsWith("[")
      ? escapeLiterals
        ? `\\${value}`
        : value
      : !escapeWhitespace && /^[ \t\n]$/u.test(value)
        ? value
        : codePoint(value),
  );
}

export function reviewAddress(address: string) {
  return (
    <bdi className={styles.address} dir="ltr">
      {reviewText(address, true)}
    </bdi>
  );
}

/** The marks that part an address in Markdown source. */
export const sourceMarks = String.raw`/\\.:?#&=%@()[\]<>`;
const marked = new RegExp(`([${sourceMarks}])`, "u");

// A left-to-right mark after each keeps right-to-left pieces in written order. It is drawn,
// not copied, and follows every mark: a changed run may hold no right-to-left letter.
export function reviewSource(text: string, escapeWhitespace = false) {
  return reviewText(text, escapeWhitespace)
    .split(marked)
    .map((part, index) =>
      index % 2 ? (
        <span className={styles.sourceMark} key={index}>
          {part}
        </span>
      ) : (
        part
      ),
    );
}

export const sourceSyntax =
  /<!--|^[ \t]*\[[^\]\n]+\]:|\]\([^()[\]\n]*?\s["']/mu;

export function fenceMetadata(source: string) {
  const lines = source.split("\n");
  const closing = lines.at(-1) ?? "";
  return [
    lines[0] ?? "",
    lines.length > 1 && closing.startsWith("```") ? closing : "",
  ];
}

export function hasFenceMetadata(source: string) {
  return fenceMetadata(source).some((line) => line.slice(3).trim());
}

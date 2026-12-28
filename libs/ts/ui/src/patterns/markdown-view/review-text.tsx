import { bareAddress, linkDestinationEnd } from "./link-destination";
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

export function reviewText(text: string, escapeWhitespace = false) {
  return text.replace(escapes, (value) =>
    value === "\\" || value.startsWith("[")
      ? escapeWhitespace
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

// Where an address starts; an entry path holds spaces as a link's or a reference's destination,
// or where a comparison's run starts with it.
const addresses = new RegExp(
  `(?<=\\]\\(|^[ \\t]*\\[[^\\]\\n]+\\]:[ \\t]*<?|(?<![\\s\\S]))entry:|entry:[^\\s<>)]+|${bareAddress}`,
  "gimu",
);

// A path with no link around it ends at its first unmatched ")" or with its line.
function pathEnd(text: string, start: number) {
  let depth = 0;
  for (let at = start; at < text.length; at++) {
    const mark = text[at];
    if (mark === "\n" || (mark === ")" && !depth)) return at;
    if (mark === "(") depth++;
    else if (mark === ")") depth--;
  }
  return text.length;
}

/** Markdown source cut at its addresses: every odd part is one whole address. */
export function sourceParts(text: string) {
  const findEnd = linkDestinationEnd(text);
  const destinations = new Set(
    Array.from(
      text.matchAll(/\[[^\[\]]*\]\(/g),
      (opening) => opening.index + opening[0].length,
    ),
  );
  const parts: string[] = [];
  let offset = 0;
  for (const { 0: address, index } of text.matchAll(addresses)) {
    if (index < offset) continue;
    // Parentheses around prose don't end an address.
    const close = destinations.has(index) ? findEnd(index) : -1;
    const spaced = address.toLowerCase() === "entry:";
    const end =
      close >= 0
        ? close
        : spaced
          ? pathEnd(text, index)
          : index + address.length;
    parts.push(text.slice(offset, index), text.slice(index, end));
    offset = end;
  }
  parts.push(text.slice(offset));
  return parts;
}

/** Markdown source reads in its own direction, except each address, which reads left to right. */
export function reviewSource(text: string, escapeWhitespace = false) {
  return sourceParts(text).map((part, index) =>
    index % 2 ? (
      <bdi className={styles.destination} dir="ltr" key={index}>
        {reviewText(part, true)}
      </bdi>
    ) : (
      reviewText(part, escapeWhitespace)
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

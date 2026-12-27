import { bareAddress } from "./link-destination";
import styles from "./markdown-view.module.css";

const unseen = /[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\p{Z}\u2800]/u
  .source;
const escapes = new RegExp(`\\\\|\\[U\\+[\\dA-F]{4,6}\\]|${unseen}`, "gu");
const invisible = new RegExp(`\\s|${unseen}`, "gu");

const codePoint = (value: string) =>
  `[U+${(value.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`;

/** What of the text draws something: two runs with the same answer look alike. */
export const drawnText = (text: string) => text.replace(invisible, "");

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

const destination = new RegExp(`(${bareAddress}|entry:[^\\s<>)]+)`, "u");

/** Markdown source reads in its own direction, except each address, which reads left to right. */
export function reviewSource(text: string, escapeWhitespace = false) {
  return text.split(destination).map((part, index) =>
    index % 2 ? (
      <bdi className={styles.destination} dir="ltr" key={index}>
        {reviewText(part)}
      </bdi>
    ) : (
      reviewText(part, escapeWhitespace)
    ),
  );
}

export const sourceSyntax =
  /<!--|^[ \t]*\[[^\]\n]+\]:|\]\([^()[\]\n]*?\s["']|^[ \t]*\|.*\\\|/mu;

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

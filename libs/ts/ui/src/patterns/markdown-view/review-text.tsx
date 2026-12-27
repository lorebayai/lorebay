import styles from "./markdown-view.module.css";

const escapes =
  /\\|\[U\+[\dA-F]{4,6}\]|[\p{Cc}\p{Cf}\p{Default_Ignorable_Code_Point}\p{Z}\u2800]/gu;

export function reviewText(text: string, escapeWhitespace = false) {
  return text.replace(escapes, (value) =>
    value === "\\" || value.startsWith("[")
      ? escapeWhitespace
        ? `\\${value}`
        : value
      : !escapeWhitespace && /^[ \t\n]$/u.test(value)
        ? value
        : `[U+${(value.codePointAt(0) ?? 0).toString(16).toUpperCase().padStart(4, "0")}]`,
  );
}

export function reviewAddress(address: string) {
  return (
    <bdi className={styles.address} dir="ltr">
      {reviewText(address, true)}
    </bdi>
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

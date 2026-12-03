import { Fragment, type ReactNode } from "react";

function inline(text: string): ReactNode {
  const parts = [];
  let start = 0;
  for (const match of text.matchAll(
    /`([^`]+)`|\*\*(\S.*?)\*\*|(?<![\w*])_(\S.*?)_(?!\w)|\[([^\]]*)\]\(([^)\s]*)\)/g,
  )) {
    parts.push(text.slice(start, match.index));
    const [, code, bold, italic, label, url] = match;
    if (code !== undefined) parts.push(<code key={match.index}>{code}</code>);
    else if (bold !== undefined)
      parts.push(<strong key={match.index}>{inline(bold)}</strong>);
    else if (italic !== undefined)
      parts.push(<em key={match.index}>{inline(italic)}</em>);
    else {
      const allowed = /^https?:\/\/\S/i.test(url ?? "");
      parts.push(
        allowed ? (
          <a href={url} target="_blank" rel="noreferrer" key={match.index}>
            {label || url}
          </a>
        ) : (
          label || url
        ),
      );
    }
    start = match.index + match[0].length;
  }
  parts.push(text.slice(start));
  return parts;
}

const linePatterns = {
  heading: /^#{1,6} (.*)/,
  bullets: /^[-*] (.*)/,
  numbers: /^\d+\. (.*)/,
  quote: /^> ?(.*)/,
};

function lineType(line: string) {
  if (line.startsWith("```")) return "fence";
  if (linePatterns.heading.test(line)) return "heading";
  if (linePatterns.bullets.test(line)) return "bullets";
  if (linePatterns.numbers.test(line)) return "numbers";
  if (linePatterns.quote.test(line)) return "quote";
  return line.trim() ? "paragraph" : "blank";
}

export function ToolbarPreview({ markdown }: { markdown: string }) {
  if (!markdown.trim()) return <p>Nothing to preview yet.</p>;
  const lines = markdown.split("\n");
  const blocks = [];
  let cursor = 0;
  while (cursor < lines.length) {
    const start = cursor++;
    const line = lines[start] ?? "";
    const kind = lineType(line);
    if (kind === "blank") continue;
    if (kind === "fence") {
      while (cursor < lines.length && lineType(lines[cursor] ?? "") !== "fence")
        cursor++;
      blocks.push(
        <pre key={start}>
          <code>{lines.slice(start + 1, cursor).join("\n")}</code>
        </pre>,
      );
      cursor++;
      continue;
    }
    if (kind === "heading") {
      blocks.push(
        <h3 key={start}>
          {inline(linePatterns.heading.exec(line)?.[1] ?? "")}
        </h3>,
      );
      continue;
    }
    while (cursor < lines.length && lineType(lines[cursor] ?? "") === kind)
      cursor++;
    const block = lines.slice(start, cursor);
    if (kind === "bullets" || kind === "numbers") {
      const List = kind === "bullets" ? "ul" : "ol";
      blocks.push(
        <List key={start}>
          {block.map((item, index) => (
            <li key={start + index}>
              {inline(linePatterns[kind].exec(item)?.[1] ?? "")}
            </li>
          ))}
        </List>,
      );
      continue;
    }
    const Paragraph = kind === "quote" ? "blockquote" : "p";
    blocks.push(
      <Paragraph key={start}>
        {block.map((item, index) => (
          <Fragment key={start + index}>
            {index > 0 && <br />}
            {inline(
              kind === "quote"
                ? (linePatterns.quote.exec(item)?.[1] ?? "")
                : item,
            )}
          </Fragment>
        ))}
      </Paragraph>,
    );
  }
  return blocks;
}

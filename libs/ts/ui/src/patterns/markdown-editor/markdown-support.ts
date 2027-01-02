import { markdownLinks } from "../markdown-view/link-destination";
import { sourceSyntax } from "../markdown-view/review-text";

const tildeFence = /^\s*~~~/m;
const indentedFence = /^[ \t]+```/m;
const fenceWithInfo = /^```[ \t]*\S/m;
const fenceLine = /^```/gm;
const fencedBlock = /^```[\s\S]*?^```[ \t]*$/gm;
const inlineCode = /`[^`\n]*`/g;
const deepHeading = /^#{4,6}\s+/m;
const setextUnderline = /^\s*(?:={2,}|-{2,})\s*$/m;
const horizontalRule = /^\s*(?:(?:-\s*){3,}|(?:\*\s*){3,}|(?:_\s*){3,})\s*$/m;
const markdownImage = /!\[[^\]]*\]\(/;
const rawHtmlTag = /<[a-zA-Z!/][^>]*>/;
const nestedListItem = /^[ \t]+(?:[-*]|\d+[.)])\s+/m;
const taskListItem = /^\s*[-*]\s+\[[ xX]\]\s+/m;
const strikethrough = /~~/;
const backslashEscape = /\\[\\`*_{}[\]()#+\-.!~|<>]/;
const htmlEntity = /&(?:#\d+|#x[0-9a-fA-F]+|[a-zA-Z][a-zA-Z0-9]+);/;
const indentedCodeLine = /^(?: {4}|\t)\S/m;
const tableDelimiter = /^\s*\|?\s*:?-{2,}:?\s*(?:\|\s*:?-{2,}:?\s*)*\|?\s*$/;

const entryBadChars = /[\s\u0000-\u001f\u007f]/;

function hasSetextUnderline(prose: string): boolean {
  const lines = prose.split("\n");
  for (let index = 1; index < lines.length; index += 1) {
    const previous = lines[index - 1];
    const current = lines[index];
    if (
      previous !== undefined &&
      current !== undefined &&
      previous.trim().length > 0 &&
      setextUnderline.test(current)
    ) {
      return true;
    }
  }
  return false;
}

function hasUnsupportedBlockquote(prose: string): boolean {
  const lines = prose.split("\n");
  let block: string[] = [];
  const flush = () => {
    if (block.length === 0) return false;
    const inner = block.join("\n");
    block = [];
    return !canEditFormatted(inner);
  };
  for (const line of lines) {
    if (/^\s*>\s?/.test(line)) {
      block.push(line.replace(/^\s*>\s?/, ""));
    } else if (flush()) {
      return true;
    }
  }
  return flush();
}

function hasTable(prose: string): boolean {
  const lines = prose.split("\n");
  for (let index = 0; index < lines.length - 1; index += 1) {
    const header = lines[index];
    const separator = lines[index + 1];
    if (
      header !== undefined &&
      separator !== undefined &&
      header.includes("|") &&
      tableDelimiter.test(separator)
    ) {
      return true;
    }
  }
  return false;
}

function isAllowedLinkTarget(target: string): boolean {
  if (/^https?:\/\//i.test(target)) return true;
  return (
    target.startsWith("entry:") &&
    target.length > "entry:".length &&
    !entryBadChars.test(target)
  );
}

/** True when the Markdown can round-trip in formatted mode without losing syntax or characters. */
export function canEditFormatted(markdown: string): boolean {
  if (!markdown.trim()) return true;
  const normalized = markdown.replace(/\r\n?/g, "\n");

  if (
    sourceSyntax.test(normalized) ||
    tildeFence.test(normalized) ||
    indentedFence.test(normalized) ||
    fenceWithInfo.test(normalized)
  ) {
    return false;
  }

  const fenceMatches = normalized.match(fenceLine);
  if (fenceMatches && fenceMatches.length % 2 !== 0) return false;

  const withoutFences = normalized.replace(fencedBlock, "");
  if (hasUnsupportedBlockquote(withoutFences)) return false;

  const prose = withoutFences
    .replace(/^\s*>\s?.*$/gm, "")
    .replace(inlineCode, "");

  if (
    hasTable(prose) ||
    deepHeading.test(prose) ||
    hasSetextUnderline(prose) ||
    horizontalRule.test(prose) ||
    markdownImage.test(prose) ||
    rawHtmlTag.test(prose) ||
    nestedListItem.test(prose) ||
    taskListItem.test(prose) ||
    strikethrough.test(prose) ||
    backslashEscape.test(prose) ||
    htmlEntity.test(prose) ||
    indentedCodeLine.test(prose)
  ) {
    return false;
  }

  for (const { target } of markdownLinks(normalized)) {
    if (!isAllowedLinkTarget(target)) return false;
  }

  return true;
}

const markdownBlockStart = /^(?:#{1,3}\s|[-*]\s|\d+[.)]\s|>\s|```)/m;
const markdownBold = /\*\*[^*\n]+\*\*/;
const markdownItalicStar = /(?<![*\w])\*[^*\s](?:[^*\n]*[^*\s])?\*(?![*\w])/;
const markdownItalicUnderscore =
  /(?<![_\w])_[^_\s](?:[^_\n]*[^_\s])?_(?![_\w])/;
const markdownInlineCode = /`[^`\n]+`/;
const markdownLink = /\[[^\[\]\n]+\]\([^\s)]+\)/;

/** True when pasted plain text appears to contain Markdown formatting marks. */
export function looksLikeMarkdown(text: string): boolean {
  return (
    markdownBlockStart.test(text) ||
    markdownBold.test(text) ||
    markdownItalicStar.test(text) ||
    markdownItalicUnderscore.test(text) ||
    markdownInlineCode.test(text) ||
    markdownLink.test(text)
  );
}

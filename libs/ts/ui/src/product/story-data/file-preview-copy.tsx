import type { FilePreviewCopy } from "../files/file-preview";

const number = new Intl.NumberFormat("en-US");
const plural = (count: number, one: string, many: string) =>
  `${number.format(count)} ${count === 1 ? one : many}`;
function pageList(pages: readonly number[]) {
  const numbers = pages.map((page) => number.format(page));
  const last = numbers.pop() ?? "";
  return numbers.length
    ? `pages ${numbers.join(", ")} and ${last}`
    : `page ${last}`;
}
export const filePreviewCopy: FilePreviewCopy = {
  attachedBy: "Attached by",
  madeBy: "Made by",
  madeFor: (recipient) => `for ${recipient}`,
  stored: "Stored",
  pageCount: (count) => plural(count, "page", "pages"),
  back: "Files",
  openTask: (taskKey) => `Open ${taskKey}`,
  tableLabel: (name, rows) => `${name}, rows 1 to ${String(rows)}`,
  rowsShown: (rows, total) =>
    `Rows 1–${number.format(rows)} of ${number.format(total)} · Download has every row`,
  resultVersion: (version) => `in result ${version}`,
  openReview: (taskKey) => `Open the review in ${taskKey}`,
  markdownViewLabel: "Show",
  renderedLabel: "Rendered",
  sourceLabel: "Source",
  markdownLabel: (title) => `${title} preview`,
  preparingTitle: "Preparing preview",
  preparingDetail: "Download works now",
  hiddenTitle: "Hidden text",
  hiddenSummary: (runs, pages) =>
    `${plural(runs, "run", "runs")} of white text on ${pageList(pages)}`,
  showHidden: (summary) => `Show hidden text (${summary})`,
  hideHidden: "Hide hidden text",
  hiddenForAgents: (runs) =>
    `Agents that read this PDF get its text without ${runs === 1 ? "this run" : "these runs"}.`,
  hiddenInDownload: "Download gives the file as stored, hidden text included.",
  hiddenShown: (pages) => `Showing hidden text on ${pageList(pages)}.`,
  hiddenHidden: "Hidden text hidden.",
  pagesLabel: (name) => `${name} pages`,
  pageView: "Page view",
  pagerLabel: (name) => `${name}, arrow keys or swipe turn pages`,
  pageLabel: (page, count) =>
    `Page ${number.format(page)} of ${number.format(count)}`,
  pageOf: (page, count) => (
    <>
      Page {page} of {count}
    </>
  ),
  railPage: (page, hidden) =>
    `Page ${number.format(page)}${hidden ? ", hidden text" : ""}`,
  hiddenTag: "Hidden in the file: white text on white",
};

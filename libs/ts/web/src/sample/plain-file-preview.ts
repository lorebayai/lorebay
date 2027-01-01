import type { PlainFilePreview } from "../api/previews";
import { requiredFixture } from "./required-fixture";
import { fileFixtures } from "./space-files";

const record = requiredFixture(fileFixtures("hidden")[0], "Crew FAQ");
const copy = requiredFixture(record.versions[0], "Crew FAQ version");

export const plainMarkdownFile = {
  ...record,
  versions: [copy],
  task: undefined,
  goal: undefined,
};
export const plainMarkdownSource = copy.source ?? "";
const lead = plainMarkdownSource
  .split("\n\n")
  .find((paragraph) => !paragraph.startsWith("#") && paragraph.trim());

export const plainMarkdownPreview: PlainFilePreview = {
  kind: "markdown",
  fault: false,
  text: {
    form: "markdown",
    hidden_runs: 1,
    cut: null,
    blocks: [
      {
        type: "heading",
        level: 1,
        children: [],
        spans: [{ text: record.title, marks: [] }],
      },
      {
        type: "paragraph",
        children: [],
        spans: [{ text: lead ?? record.title, marks: [] }],
      },
      {
        type: "html_as_text",
        children: [],
        spans: [
          { text: `<!-- ${record.hiddenText ?? ""} -->`, marks: ["hidden"] },
        ],
      },
    ],
  },
};

const unsupported = requiredFixture(
  fileFixtures("no-preview")[0],
  "Stored file",
);
export const faultedFile = { ...unsupported, preview: undefined };
export const faultedPreview: PlainFilePreview = {
  kind: unsupported.kindCode ?? "other",
  fault: true,
};

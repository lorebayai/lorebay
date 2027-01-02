import { Button } from "@lorebay/ui/button";
import { TaskPageView, type TaskPageViewProps } from "./task-page-view";
import type { Scene } from "./model";
import type { AnswerRecord, TaskRequestOutcome } from "./use-task";
import {
  relayedVerdicts,
  replacedTaskReview,
  taskSample,
} from "../../../../sample/task";
import {
  createRef,
  useImperativeHandle,
  useRef,
  useState,
  type Ref,
} from "react";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../../../../routes";
import { SampleAppFrame } from "../../../../sample/frame-search";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import { sampleReader } from "../../../../sample/story-account";
import { SpaceStoryDestination } from "../../../../sample/space-story-route";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { expect, userEvent, waitFor, within } from "storybook/test";
import {
  refuseClipboard,
  trackClipboardRefusal,
} from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskStory } from "../../../../sample/task-story";
import { readToEnd } from "../../../../sample/story-read-first";
import { useCommentsStory } from "../../../../sample/comments";

const meta = {
  title: "Spaces/Tasks/Task page/Task record",
  component: TaskStory,
  parameters: { layout: "fullscreen" },
  args: { state: "review" },
} satisfies Meta<typeof TaskStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "Task page, a result waiting for review",
  args: { state: "review" },
};

export const ReplacedResultOpen: Story = {
  name: "Replaced result with a review waiting",
  args: { state: "replaced-result-open" },
  async play({ canvas }) {
    const notice = await canvas.findByText(/was replaced by result version 2/);
    await expect(
      within(notice.parentElement ?? notice).getByRole("link"),
    ).toHaveAttribute(
      "href",
      routePath("request", {
        namespace: world.org.slug,
        space: "crew",
        key: replacedTaskReview.nextRequest,
      }),
    );
  },
};

export const ReplacedResultClosed: Story = {
  name: "Replaced result without a review waiting",
  args: { state: "replaced-result-closed" },
};

export const DefaultPhone: Story = {
  name: "Phone, a result waiting for review",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Versions: Story = {
  name: "Versions",
  args: { state: "review" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await view.findByRole("button", {
        name: /^Earlier versions(?:\s|\u00b7)+\d+$/u,
      }),
    );
    await userEvent.click(
      await view.findByRole("button", { name: "Version 2" }),
    );
    await waitFor(async () => {
      await expect(
        await page.findByRole("button", { name: /^Version 1\b/u }),
      ).toBeVisible();
    });
    await userEvent.tab();
    await waitFor(async () => {
      const focused = canvasElement.ownerDocument.activeElement;
      await expect(focused).toBeInstanceOf(HTMLElement);
      await expect(focused).toHaveAttribute("data-focus-origin", "keyboard");
      await expect(getComputedStyle(focused as HTMLElement).outlineStyle).toBe(
        "solid",
      );
    });
  },
};

export const PhoneVersions: Story = {
  name: "Phone · versions",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await view.findByRole("button", { name: "See details" }),
    );
    const drawer = await page.findByRole("dialog", { name: "Details" });
    await userEvent.click(
      await within(drawer).findByRole("button", {
        name: /^Earlier versions(?:\s|\u00b7)+\d+$/u,
      }),
    );
    await userEvent.click(
      await within(drawer).findByRole("button", { name: "Version 2" }),
    );
    await expect(page.getByText("Versions")).toBeVisible();
    await expect(
      await page.findByRole("button", { name: /^Version 1\b/u }),
    ).toBeVisible();
  },
};

export const CompareTwoVersions: Story = {
  name: "Compare two versions",
  args: { state: "review" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(
      await view.findByRole("button", {
        name: /^Earlier versions(?:\s|\u00b7)+\d+$/u,
      }),
    );
    await userEvent.click(await view.findByRole("button", { name: "Compare" }));
    await expect(
      await view.findByRole("region", { name: "Compare versions" }),
    ).toBeVisible();
    await expect(view.getByText("3 changes")).toBeVisible();
    await expect(
      view.getByRole("button", { name: "Older version: Version 1" }),
    ).toBeVisible();
    await expect(
      view.getByRole("button", { name: "Newer version: Version 2" }),
    ).toBeVisible();
    const olderColumn = await view.findByRole("group", {
      name: "Older version table, scrolls sideways",
    });
    const newerColumn = await view.findByRole("group", {
      name: "Newer version table, scrolls sideways",
    });
    await waitFor(async () => {
      await expect(olderColumn.querySelector("del")?.textContent).toContain(
        "20",
      );
      await expect(newerColumn.querySelector("ins")?.textContent).toContain(
        "25",
      );
    });
    await userEvent.click(view.getByRole("button", { name: "Swap versions" }));
    await expect(
      view.getByRole("button", { name: "Older version: Version 2" }),
    ).toBeVisible();
    await expect(
      view.getByRole("button", { name: "Newer version: Version 1" }),
    ).toBeVisible();
    await expect(view.getByText("3 changes")).toBeVisible();
    await waitFor(async () => {
      await expect(olderColumn.querySelector("del")?.textContent).toContain(
        "25",
      );
      await expect(olderColumn.querySelector("ins")).toBeNull();
      await expect(newerColumn.querySelector("ins")?.textContent).toContain(
        "20",
      );
      await expect(newerColumn.querySelector("del")).toBeNull();
    });
  },
};

export const CompareTwoVersionsPhone: Story = {
  name: "Compare two versions on a phone",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CompareAsksCounter: Story = {
  name: "Compare · asks counter returns to the reader",
  args: { state: "review" },
};

export const ReviewVersion1Earlier: Story = {
  name: "Review version 1 · earlier version",
  args: { state: "earlier-version" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    await expect(
      await view.findByText("Reading version 1 · version 2 is the latest"),
    ).toBeVisible();
    await expect(
      view.getByRole("button", { name: "Back to version 2" }),
    ).toBeVisible();
  },
};

export const ReviewVersion1EarlierPhone: Story = {
  name: "Review version 1 · earlier version on a phone",
  args: { state: "earlier-version", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: ReviewVersion1Earlier.play,
};

export const ReviewV1: Story = {
  name: "Review · version 1",
  args: { state: "review-v1" },
};

export const ReviewV1Phone: Story = {
  name: "Review · version 1 on a phone",
  args: { state: "review-v1", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FileTested: Story = {
  name: "Tested open · an item open",
  args: { state: "file-tested" },
};

export const FileTestedPhone: Story = {
  name: "Tested open · an item open on a phone",
  args: { state: "file-tested", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TestedEvidenceFile: Story = {
  name: "Tested evidence opens its file in Details",
  args: { state: "file-tested" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /plan-sheet-check\.csv/u }),
    );
    const file = await page.findByRole("region", {
      name: "File view · \u2068Plan sheet check\u2069",
    });
    await waitFor(async () => {
      await expect(file).toBeVisible();
    });
  },
};

export const TestedEvidenceFilePhone: Story = {
  ...TestedEvidenceFile,
  name: "Tested evidence opens its file in Details on a phone",
  args: { state: "file-tested", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneTested: Story = {
  name: "Phone · Tested",
  args: { state: "file-tested", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FileCommentsStayWithFile: Story = {
  name: "File comments stay with their file",
  args: { state: "review" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    const thread = { name: "Comments on this file" };
    await expect(await view.findByRole("region", thread)).toBeVisible();
    await userEvent.click(view.getByRole("tab", { name: /^Launch email/u }));
    await waitFor(async () => {
      await expect(view.queryByRole("region", thread)).not.toBeInTheDocument();
    });
  },
};

export const FileOpen: Story = {
  name: "Details open · files",
  args: { state: "file-open" },
};

export const FileOpenPhone: Story = {
  name: "Details open · files on a phone",
  args: { state: "file-open", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RequestChanges: Story = {
  name: "Request changes",
  args: { state: "changes" },
};

export const RequestChangesPhone: Story = {
  name: "Request changes on a phone",
  args: { state: "changes", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RequestChangesGone: Story = {
  name: "Request changes, agent gone",
  args: { state: "changes-agent-gone" },
};

export const RequestChangesGonePhone: Story = {
  ...RequestChangesGone,
  name: "Request changes, agent gone on a phone",
  args: { state: "changes-agent-gone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CompactVerdictGone: Story = {
  name: "Compact verdict, agent gone",
  args: { state: "compact-verdict-gone" },
};

export const CompactVerdictGonePhone: Story = {
  ...CompactVerdictGone,
  name: "Compact verdict, agent gone on a phone",
  args: { state: "compact-verdict-gone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Decline: Story = { name: "Decline", args: { state: "decline" } };

export const DeclinePhone: Story = {
  name: "Decline on a phone",
  args: { state: "decline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneReviewSheet: Story = {
  name: "Phone · the review sheet",
  args: { state: "review-sheet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneReviewSheetFailedCheck: Story = {
  name: "Phone · the review sheet with a failed check",
  args: { state: "review-sheet-failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const sheet = within(
      await within(canvasElement.ownerDocument.body).findByRole("dialog"),
    );
    const [first] = sheet.getAllByRole("button", {
      name: /^(Failed|Claimed pass|Not checked)/u,
    });
    await expect(first).toHaveAccessibleName(/^Failed/u);
    await expect(sheet.getByText(/Deliverables \d/u)).toBeInTheDocument();
    await expect(
      sheet.getByRole("radio", { name: "Looks good" }),
    ).not.toBeChecked();
  },
};

export const ReviewSheetCheckSendsNoVerdict: Story = {
  name: "Review sheet · recording a check sends no verdict",
  args: { state: "review-sheet" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: /^Review version/u }),
    );
    await userEvent.click(sheet.getByRole("button", { name: /^Tested/u }));
    await userEvent.click(
      await sheet.findByRole("button", {
        name: /Reads clearly to a dispatcher/u,
      }),
    );
    await userEvent.click(
      await sheet.findByRole("button", { name: "Check this" }),
    );
    await userEvent.click(await sheet.findByRole("button", { name: "Fail" }));
    await userEvent.type(
      await sheet.findByRole("textbox", { name: "What did you see?" }),
      "Too much jargon for a dispatcher.",
    );
    await userEvent.click(
      sheet.getByRole("button", { name: "Record failure" }),
    );
    await waitFor(async () => {
      await expect(
        sheet.queryByRole("button", { name: "Record failure" }),
      ).not.toBeInTheDocument();
    });
    await expect(
      sheet.getByText("Too much jargon for a dispatcher."),
    ).toBeVisible();
    await expect(
      sheet.getByRole("radio", { name: /^(Looks good|Accept version \d+)$/u }),
    ).toBeChecked();
  },
};

export const PhoneTaskMenu: Story = {
  name: "Phone · the task menu",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", {
        name: "More for \u2068Crew FAQ and emails\u2069",
      }),
    );
  },
};

export const CheckVerifiedItem: Story = {
  name: "Check a Verified item",
  args: { state: "check" },
};

export const CheckVerifiedItemPhone: Story = {
  name: "Check a Verified item on a phone",
  args: { state: "check", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Accepted: Story = {
  name: "Accepted just now",
  args: { state: "accepted" },
};

export const AcceptedPhone: Story = {
  name: "Accepted just now on a phone",
  args: { state: "accepted", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AcceptedOthers: Story = {
  name: "Accepted · seen by others",
  args: { state: "accepted-others" },
};

export const AcceptedOthersPhone: Story = {
  name: "Accepted · seen by others on a phone",
  args: { state: "accepted-others", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ServedPassages: Story = {
  name: "A result waiting for review with passages, served",
  args: { state: "served-passages" },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      const blocks = [
        ...canvasElement.querySelectorAll<HTMLElement>(
          "[data-block][data-ask]",
        ),
      ];
      await expect(blocks).toHaveLength(2);
      await expect(blocks.map((block) => block.dataset.ask)).toEqual([
        "1",
        "2",
      ]);
      const first = blocks[0];
      if (!first) throw new Error("missing first ask block");
      await expect(
        within(first).getByText(
          "Keep the heading plain so the help center can match it.",
        ),
      ).toBeVisible();
    });
    await expect(
      canvas.queryByRole("button", { name: "Compare" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("group", { name: "Reading mode" }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Details" }));
    await userEvent.click(
      await page.findByRole("button", { name: /Reviewer notes/u }),
    );
    await waitFor(async () => {
      await expect(
        page.getByText(
          "Add the support handoff link once the help center page is live.",
        ),
      ).toBeVisible();
    });
  },
};

export const ServedPassagesPhone: Story = {
  name: "A result waiting for review with passages, served on a phone",
  args: { state: "served-passages", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const bar = canvasElement.querySelector<HTMLElement>(
      "[data-result-decision-bar]",
    );
    if (!bar) throw new Error("missing decision bar");
    const readRest = within(bar).getByRole("button", { name: "Read the rest" });
    await expect(readRest).toBeVisible();
    await userEvent.click(readRest);
    await waitFor(async () => {
      await expect(
        canvasElement.querySelector("[data-phone-preview-clip]"),
      ).toBeNull();
    });
    await expect(view.getByRole("region")).toBeVisible();
  },
};

export const ServedPassagesSecondFile: Story = {
  name: "A result waiting for review with passages in two files, served",
  args: { state: "served-passages-two-files" },
};

export const FailedCheckAutoOpen: Story = {
  name: "Failed check opens automatically on the page",
  args: { state: "review-sheet-failed" },
  async play({ canvasElement }) {
    await waitFor(async () => {
      const trigger = canvasElement.querySelector<HTMLButtonElement>(
        '[data-result-checks] button[aria-expanded="true"], [data-result-decision-bar] button[aria-expanded="true"]',
      );
      await expect(trigger).not.toBeNull();
    });
    const checks = canvasElement.querySelector<HTMLElement>(
      "[data-result-checks]",
    );
    if (!checks) throw new Error("missing result checks");
    const [first] = within(checks).getAllByRole("button", {
      name: /^(Failed|Claimed pass|Not checked)/u,
    });
    await expect(first).toHaveAccessibleName(/^Failed/u);
  },
};

export const FailedCheckLongList: Story = {
  name: "Failed check · 14 items with 12th failed",
  args: { state: "failed-check-long" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    const trigger = await view.findByRole("button", {
      name: "0 of 14 checked",
    });
    await expect(trigger).toHaveAttribute("aria-expanded", "true");
    const checks = canvasElement.querySelector<HTMLElement>(
      "[data-result-checks]",
    );
    if (!checks) throw new Error("missing result checks");
    const rows = within(checks).getAllByRole("button", {
      name: /Help center article/u,
    });
    await expect(rows).toHaveLength(14);
    await expect(rows[0]).toHaveAccessibleName(/article 12\b/u);
    await expect(rows[1]).toHaveAccessibleName(/article 1\b/u);
  },
};

export const FailedCheckLongListPhone: Story = {
  ...FailedCheckLongList,
  name: "Failed check · 14 items with 12th failed on a phone",
  args: { state: "failed-check-long", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ServedPassagesSecondFilePhone: Story = {
  name: "A result waiting for review with passages in two files, served on a phone",
  args: { state: "served-passages-two-files", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ServedJsonPassages: Story = {
  name: "A result with a JSON file and two passages, served",
  args: { state: "served-passages-json" },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const preBlocks = () => [
      ...canvasElement.querySelectorAll<HTMLElement>("[data-block] pre"),
    ];
    const expected = [
      "[",
      "  {",
      '    "plan": "Crew",',
      '    "users": 25,',
      '    "teams": 3,',
      '    "handoff": "https://lorebay.example.com/crew/support-handoff?source=faq&plan=crew"',
      "  },",
      "",
      "  {",
      '    "plan": "Team",',
      '    "users": 10,',
      '    "teams": 2,',
      '    "handoff": "https://lorebay.example.com/team/support-handoff?source=faq&plan=team"',
      "  }",
      "]",
      "",
    ].join("\n");
    await waitFor(async () => {
      const asks = [
        ...canvasElement.querySelectorAll<HTMLElement>(
          "[data-block][data-ask]",
        ),
      ];
      await expect(asks).toHaveLength(2);
      await expect(asks.map((block) => block.dataset.ask)).toEqual(["1", "2"]);
      const first = asks[0];
      const second = asks[1];
      if (!first || !second) throw new Error("missing JSON ask blocks");
      await expect(
        within(first).getByText(
          "Confirm the Crew limit before this goes to support.",
        ),
      ).toBeVisible();
      await expect(
        within(second).getByText(
          "Check the Team limit against the plan sheet.",
        ),
      ).toBeVisible();
    });
    await userEvent.click(canvas.getByRole("button", { name: /^Details/u }));
    const asksButton = await canvas.findByRole("button", { name: "2 asks" });
    await waitFor(async () => {
      await expect(asksButton).toBeVisible();
    });
    await expect(
      canvas.queryByRole("button", { name: "Read from the start" }),
    ).toBeNull();
    await userEvent.click(asksButton);
    await userEvent.click(
      await canvas.findByRole("button", { name: "Read from the start" }),
    );
    await waitFor(async () => {
      const blocks = preBlocks();
      await expect(blocks).toHaveLength(3);
      await expect(blocks.map((block) => block.textContent).join("\n")).toBe(
        expected,
      );
    });
  },
};

export const ServedJsonPassagesPhone: Story = {
  name: "A result with a JSON file and two passages, served on a phone",
  args: { state: "served-passages-json", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "See details" }),
    );
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(dialog.getByRole("button", { name: "2 asks" }));
    await userEvent.click(
      await page.findByRole("button", { name: "Read from the start" }),
    );
    await waitFor(async () => {
      const blocks = [
        ...canvasElement.querySelectorAll<HTMLElement>("[data-block] pre"),
      ];
      await expect(blocks).toHaveLength(3);
    });
  },
};

export const ServedPreformatted: Story = {
  name: "A result with a code file and a CSV file, served",
  args: { state: "served-passages-pre" },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const preBlocks = () => [
      ...canvasElement.querySelectorAll<HTMLElement>("[data-block] pre"),
    ];
    const joined = () =>
      preBlocks()
        .map((block) => block.textContent)
        .join("\n");
    const code = [
      "export function uniqueUsers(rows: string[]): number {",
      "  const seen = new Set<string>();",
      "",
      "  for (const row of rows) seen.add(row);",
      "  return seen.size;",
      "}",
      "",
    ].join("\n");
    const csv = [
      "id,name,note",
      '1,Ada,"first line',
      "",
      'second line"',
      '2,Ben,"plain note"',
      "",
    ].join("\n");
    await expect(
      canvas.queryByRole("button", { name: "Read from the start" }),
    ).toBeNull();
    await waitFor(async () => {
      await expect(preBlocks()).toHaveLength(2);
      await expect(joined()).toBe(code);
    });
    await userEvent.click(canvas.getByRole("tab", { name: /Import rows/u }));
    await waitFor(async () => {
      await expect(
        canvas.getByRole("region", { name: "Import rows" }),
      ).toBeVisible();
    });
    await expect(
      canvas.queryByRole("button", { name: "Read from the start" }),
    ).toBeNull();
    await waitFor(async () => {
      await expect(preBlocks()).toHaveLength(2);
      await expect(joined()).toBe(csv);
    });
  },
};

export const ServedPreformattedPhone: Story = {
  name: "A result with a code file and a CSV file, served on a phone",
  args: { state: "served-passages-pre", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DoneWithMarkdownResult: Story = {
  name: "A done task with a Markdown result",
  args: { state: "served-done" },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const codeBlock = await canvas.findByRole("region", { name: "Code block" });
    await waitFor(async () => {
      await expect(codeBlock).toHaveAttribute("data-markdown-scroll", "");
      await expect(codeBlock).not.toHaveAttribute("data-fade-start");
      await expect(codeBlock).toHaveAttribute("data-fade-end", "");
    });
  },
};

export const DoneWithMarkdownResultPhone: Story = {
  name: "A done task with a Markdown result on a phone",
  args: { state: "served-done", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const canvas = within(canvasElement);
    const table = await canvas.findByRole("region", {
      name: "Table, scrolls sideways",
    });
    const codeBlock = await canvas.findByRole("region", { name: "Code block" });
    await waitFor(async () => {
      await expect(table).toHaveAttribute("data-markdown-scroll", "");
      await expect(table).not.toHaveAttribute("data-fade-start");
      await expect(table).toHaveAttribute("data-fade-end", "");
      await expect(codeBlock).toHaveAttribute("data-markdown-scroll", "");
      await expect(codeBlock).not.toHaveAttribute("data-fade-start");
      await expect(codeBlock).toHaveAttribute("data-fade-end", "");
    });
  },
};

function summaryAfterFile(phone: boolean): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    const role = phone ? "button" : "tab";
    const summary = await canvas.findByRole(role, { name: "Summary" });
    await expect(summary).toHaveAttribute(
      phone ? "aria-pressed" : "aria-selected",
      "true",
    );
    await userEvent.click(canvas.getByRole(role, { name: "plans.json" }));
    await waitFor(async () => {
      await expect(
        canvas.queryByRole("region", { name: "Code block" }),
      ).not.toBeInTheDocument();
    });
    await userEvent.click(summary);
    await expect(
      await canvas.findByRole("region", { name: "Code block" }),
    ).toBeVisible();
  };
}

export const SummaryAfterFile: Story = {
  name: "A delivered summary comes back after a file",
  args: { state: "served-done" },
  play: summaryAfterFile(false),
};

export const SummaryAfterFilePhone: Story = {
  name: "A delivered summary comes back after a file on a phone",
  args: { state: "served-done", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: summaryAfterFile(true),
};

export const DoneWithLinks: Story = {
  name: "A task with links",
  args: { state: "served-links" },
};

export const DoneWithLinksPhone: Story = {
  name: "A task with links on a phone",
  args: { state: "served-links", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorkingWithResultSoFar: Story = {
  name: "A working task with a result so far",
  args: { state: "served-working" },
};

export const WorkingWithResultSoFarPhone: Story = {
  name: "A working task with a result so far on a phone",
  args: { state: "served-working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FailedWithReasonOnly: Story = {
  name: "A failed task with only its reason",
  args: { state: "served-failed" },
};

export const FailedWithReasonOnlyPhone: Story = {
  name: "A failed task with only its reason on a phone",
  args: { state: "served-failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FailedWithDetails: Story = {
  name: "A failed task with tried, needs and next",
  args: { state: "served-failed-details" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Activity/u }),
    );
    await waitFor(async () => {
      await expect(canvas.getByText("Tried")).toBeVisible();
      await expect(
        canvas.getByText(/default deck password twice/u),
      ).toBeVisible();
      await expect(canvas.getByText("Needs")).toBeVisible();
      await expect(canvas.getByText("Next")).toBeVisible();
    });
  },
};

export const FailedWithDetailsPhone: Story = {
  name: "A failed task with tried, needs and next on a phone",
  args: { state: "served-failed-details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "See details" }),
    );
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await dialog.findByRole("button", { name: /^What happened/u }),
    );
    await waitFor(async () => {
      await expect(dialog.getByText("Tried")).toBeVisible();
      await expect(
        dialog.getByText(/default deck password twice/u),
      ).toBeVisible();
      await expect(dialog.getByText("Needs")).toBeVisible();
      await expect(dialog.getByText("Next")).toBeVisible();
    });
  },
};

export const CanceledWithPartialResult: Story = {
  name: "A canceled task with a partial result",
  args: { state: "served-canceled" },
};

export const CanceledWithPartialResultPhone: Story = {
  name: "A canceled task with a partial result on a phone",
  args: { state: "served-canceled", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CanceledWithSideEffects: Story = {
  name: "A canceled task with side effects",
  args: { state: "served-canceled-side-effects" },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await expect(canvas.getByText(/^Side effects:?$/u)).toBeVisible();
    await expect(
      canvas.getByText(/Removed the draft blog post/u),
    ).toBeVisible();
  },
};

export const CanceledWithSideEffectsPhone: Story = {
  ...CanceledWithSideEffects,
  name: "A canceled task with side effects on a phone",
  args: { state: "served-canceled-side-effects", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Returned: Story = {
  name: "Task page, returned",
  args: { state: "returned" },
};

export const ReturnedPhone: Story = {
  name: "Task page, returned on a phone",
  args: { state: "returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReturnedOther: Story = {
  name: "Returned · other member",
  args: { state: "returned-other" },
};

export const ReturnedOtherPhone: Story = {
  name: "Returned · other member on a phone",
  args: { state: "returned-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReturnedAgentGone: Story = {
  name: "Task page, returned, agent gone",
  args: { state: "returned-agent-gone" },
};

export const ReturnedAgentGonePhone: Story = {
  ...ReturnedAgentGone,
  name: "Task page, returned, agent gone on a phone",
  args: { state: "returned-agent-gone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MayNotAccept: Story = {
  name: "May not accept",
  args: { state: "may-not-accept" },
};

export const MayNotAcceptPhone: Story = {
  name: "May not accept on a phone",
  args: { state: "may-not-accept", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HiddenText: Story = {
  name: "A file has hidden text",
  args: { state: "hidden-text" },
};

export const HiddenTextPhone: Story = {
  name: "A file has hidden text on a phone",
  args: { state: "hidden-text", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Stale: Story = {
  name: "Stale verdict · latest version",
  args: { state: "stale" },
};

export const StalePhone: Story = {
  name: "Stale verdict · latest version on a phone",
  args: { state: "stale", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Delivered: Story = {
  name: "Task page, delivered with no review",
  args: { state: "delivered" },
};

export const DeliveredPhone: Story = {
  name: "Task page, delivered with no review on a phone",
  args: { state: "delivered", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeliveredDetails: Story = {
  name: "Delivered · details",
  args: { state: "delivered-details" },
};

export const DeliveredDetailsPhone: Story = {
  name: "Delivered · details on a phone",
  args: { state: "delivered-details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeliveredTested: Story = {
  name: "Delivered · Tested",
  args: { state: "delivered-tested" },
};

export const DeliveredTestedPhone: Story = {
  name: "Delivered · Tested on a phone",
  args: { state: "delivered-tested", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeliveredVerdict: Story = {
  name: "Delivered · before accepting",
  args: { state: "delivered-verdict" },
};

export const DeliveredVerdictPhone: Story = {
  name: "Delivered · before accepting on a phone",
  args: { state: "delivered-verdict", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AcceptedActions: Story = {
  name: "Accepted · request changes",
  args: { state: "accepted-actions" },
};

export const AcceptedActionsPhone: Story = {
  name: "Accepted · request changes on a phone",
  args: { state: "accepted-actions", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReturnedActions: Story = {
  name: "Returned · before accepting",
  args: { state: "returned-actions" },
};

export const ReturnedActionsPhone: Story = {
  name: "Returned · before accepting on a phone",
  args: { state: "returned-actions", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DetailsRecord: Story = {
  name: "Review · task record",
  args: { state: "details-record" },
};

export const DetailsRecordPhone: Story = {
  name: "Review · task record on a phone",
  args: { state: "details-record", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AskForReview: Story = {
  name: "Ask for review",
  args: { state: "ask-for-review" },
};

export const AskForReviewPhone: Story = {
  name: "Ask for review on a phone",
  args: { state: "ask-for-review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Planned: Story = {
  name: "Task page, planned",
  args: { state: "planned" },
};

export const PlannedPhone: Story = {
  name: "Task page, planned on a phone",
  args: { state: "planned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Working: Story = {
  name: "Task page, working",
  args: { state: "working" },
};

export const WorkingPhone: Story = {
  name: "Task page, working on a phone",
  args: { state: "working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Subtasks: Story = {
  name: "Working · sub-tasks",
  args: { state: "subtasks" },
};

export const SubtasksPhone: Story = {
  name: "Working · sub-tasks on a phone",
  args: { state: "subtasks", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SubTask: Story = {
  name: "Planned · sub-task",
  args: { state: "sub-task" },
};

export const SubTaskPhone: Story = {
  name: "Planned · sub-task on a phone",
  args: { state: "sub-task", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorkingSteps: Story = {
  name: "Working · steps",
  args: { state: "working-steps" },
};

export const WorkingStepsPhone: Story = {
  name: "Working · steps on a phone",
  args: { state: "working-steps", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorkingQuiet: Story = {
  name: "Working · quiet",
  args: { state: "working-quiet" },
};

export const WorkingQuietPhone: Story = {
  name: "Working · quiet on a phone",
  args: { state: "working-quiet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Waiting: Story = {
  name: "Task page, waiting on a person",
  args: { state: "waiting" },
};

export const WaitingPhone: Story = {
  name: "Task page, waiting on a person on a phone",
  args: { state: "waiting", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingAnswer: Story = {
  name: "Answer a question",
  args: { state: "waiting-answer" },
};

export const WaitingAnswerPhone: Story = {
  name: "Question open on a phone",
  args: { state: "waiting-answer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Other: Story = {
  name: "Waiting on Miles",
  args: { state: "other" },
};

export const OtherPhone: Story = {
  name: "Waiting on Miles on a phone",
  args: { state: "other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingHolds: Story = {
  name: "Waiting on a question and an approval",
  args: { state: "served-waiting-holds" },
};

export const WaitingHoldsPhone: Story = {
  name: "Waiting on a question and an approval on a phone",
  args: { state: "served-waiting-holds", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CancelTask: Story = {
  name: "Cancel a task",
  args: { state: "cancel" },
};

export const CancelTaskPhone: Story = {
  name: "Cancel a task on a phone",
  args: { state: "cancel", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const cancelReason = "Support is writing these notes themselves.";

async function submitCancel({
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const page = within(canvasElement.ownerDocument.body);
  const reason = await page.findByRole("textbox", {
    name: "Reason (required)",
  });
  await waitFor(async () => {
    await expect(
      page.getByRole("button", { name: "Keep the task" }),
    ).toHaveFocus();
  });
  await userEvent.type(reason, cancelReason);
  await userEvent.click(page.getByRole("button", { name: "Cancel task" }));
  await expect(reason).toHaveValue(cancelReason);
  return page;
}

export const CancelPending: Story = {
  name: "Cancel pending",
  args: { state: "served-cancel-pending" },
  async play(context) {
    const page = await submitCancel(context);
    await expect(
      page.getByRole("button", { name: "Cancel task" }),
    ).toHaveAttribute("aria-busy", "true");
    const keep = page.getByRole("button", { name: "Keep the task" });
    await expect(keep).toHaveAttribute("aria-disabled", "true");
    await expect(keep).toHaveAttribute("data-disabled", "");
    await context.userEvent.click(keep);
    await expect(page.getByRole("alertdialog")).toBeInTheDocument();
  },
};

export const CancelPendingPhone: Story = {
  ...CancelPending,
  name: "Cancel pending on a phone",
  args: { ...CancelPending.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CancelRefused: Story = {
  name: "Cancel refused",
  args: { state: "served-cancel-refused" },
  async play(context) {
    const page = await submitCancel(context);
    await expect(
      await page.findByRole("alert", undefined, { timeout: 3_000 }),
    ).toHaveTextContent("T-62 isn’t abandoned, so only its agent ends it.");
    const refusedConfirm = page.getByRole("button", {
      name: "Cancel task",
    });
    await expect(refusedConfirm).toBeVisible();
    await expect(refusedConfirm).toHaveAttribute("aria-disabled", "true");
    await expect(refusedConfirm).toHaveAttribute("data-disabled", "");
    await expect(
      page.getByRole("textbox", { name: "Reason (required)" }),
    ).toHaveValue(cancelReason);
  },
};

export const CancelRefusedPhone: Story = {
  ...CancelRefused,
  name: "Cancel refused on a phone",
  args: { ...CancelRefused.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Failed: Story = {
  name: "Task page, failed",
  args: { state: "failed" },
};

export const FailedPhone: Story = {
  name: "Task page, failed on a phone",
  args: { state: "failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Canceled: Story = {
  name: "Task page, canceled",
  args: { state: "canceled" },
};

export const CanceledPhone: Story = {
  name: "Task page, canceled on a phone",
  args: { state: "canceled", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorkingSponsor: Story = {
  name: "Working · sponsor’s stop prompt",
  args: { state: "working-sponsor" },
};

export const WorkingSponsorPhone: Story = {
  name: "Working · sponsor’s stop prompt on a phone",
  args: { state: "working-sponsor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const QuietOther: Story = {
  name: "Quiet · ask the sponsor",
  args: { state: "quiet-other" },
};

export const QuietOtherPhone: Story = {
  name: "Quiet · ask the sponsor on a phone",
  args: { state: "quiet-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CancelLead: Story = {
  name: "Cancel · as space lead",
  args: { state: "cancel-lead" },
};

export const CancelLeadPhone: Story = {
  name: "Cancel · as space lead on a phone",
  args: { state: "cancel-lead", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FailedOther: Story = {
  name: "Failed · ask the sponsor to retry",
  args: { state: "failed-other" },
};

export const FailedOtherPhone: Story = {
  name: "Failed · ask the sponsor to retry on a phone",
  args: { state: "failed-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ViewerResult: Story = {
  name: "Viewer · result",
  args: { state: "viewer-result" },
};

export const ViewerResultPhone: Story = {
  name: "Viewer · result on a phone",
  args: { state: "viewer-result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ViewerWorking: Story = {
  name: "Viewer · working task",
  args: { state: "viewer-working" },
};

export const ViewerWorkingPhone: Story = {
  name: "Viewer · working task on a phone",
  args: { state: "viewer-working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotStarted: Story = {
  name: "Planned · not started",
  args: { state: "not-started" },
};

export const NotStartedPhone: Story = {
  name: "Planned · not started on a phone",
  args: { state: "not-started", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const UpstreamCanceled: Story = {
  name: "Planned · upstream canceled",
  args: { state: "upstream-canceled" },
};

export const UpstreamCanceledPhone: Story = {
  name: "Planned · upstream canceled on a phone",
  args: { state: "upstream-canceled", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotInPlan: Story = {
  name: "Working · left out of the plan",
  args: { state: "not-in-plan" },
};

export const NotInPlanPhone: Story = {
  name: "Working · left out of the plan on a phone",
  args: { state: "not-in-plan", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ClaimLapsed: Story = {
  name: "Working · claim lapsed in Details",
  args: { state: "claim-lapsed" },
};

export const ClaimLapsedPhone: Story = {
  name: "Working · claim lapsed in Details on a phone",
  args: { state: "claim-lapsed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EndedWithoutResult: Story = {
  name: "Failed · ended without a result",
  args: { state: "ended-without-result" },
};

export const EndedWithoutResultPhone: Story = {
  name: "Failed · ended without a result on a phone",
  args: { state: "ended-without-result", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoReviewer: Story = {
  name: "Done · no reviewer eligible",
  args: { state: "no-reviewer" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    await expect(
      view.getByText("No one else can review here yet"),
    ).toBeVisible();
    await waitFor(async () => {
      const readRest = view.queryByRole("button", { name: "Read the rest" });
      if (readRest) await userEvent.click(readRest);
      await readToEnd(view);
      await expect(
        view.getByRole("button", { name: "Looks good" }),
      ).toBeVisible();
    });
  },
};

export const NoReviewerPhone: Story = {
  name: "Done · no reviewer eligible on a phone",
  args: { state: "no-reviewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      const readRest = page.queryByRole("button", { name: "Read the rest" });
      if (readRest) await userEvent.click(readRest);
      await expect(
        page.getByRole("button", { name: "Looks good" }),
      ).toBeVisible();
    });
    await userEvent.click(
      await page.findByRole("button", { name: "See details" }),
    );
    const dialog = within(await page.findByRole("dialog"));
    await expect(
      dialog.getByText("No one else can review here yet"),
    ).toBeVisible();
  },
};

export const AlreadyAnswered: Story = {
  name: "Question · already answered",
  args: { state: "already-answered" },
};

export const AlreadyAnsweredPhone: Story = {
  name: "Question · already answered on a phone",
  args: { state: "already-answered", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RetryStarted: Story = {
  name: "Retry · new linked task",
  args: { state: "retry-started" },
};

export const RetryStartedPhone: Story = {
  name: "Retry · new linked task on a phone",
  args: { state: "retry-started", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FollowUpStarted: Story = {
  name: "Follow-up · new linked task",
  args: { state: "follow-up-started" },
};

export const FollowUpStartedPhone: Story = {
  name: "Follow-up · new linked task on a phone",
  args: { state: "follow-up-started", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FileComments: Story = {
  name: "Comments on a file",
  args: { state: "file-comments" },
};

export const FileCommentsPhone: Story = {
  name: "Comments on a file on a phone",
  args: { state: "file-comments", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Gate: Story = {
  name: "Ask-first approval",
  args: { state: "gate" },
};

export const GatePhone: Story = {
  name: "Approval · ask-first gate on a phone",
  args: { state: "gate", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Approval: Story = {
  name: "Approval · no gate",
  args: { state: "approval" },
};

export const ApprovalPhone: Story = {
  name: "Approval · no gate on a phone",
  args: { state: "approval", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const GateStepUp: Story = {
  name: "Approval · step-up",
  args: { state: "gate-step-up" },
};

export const GateStepUpPhone: Story = {
  name: "Approval · step-up on a phone",
  args: { state: "gate-step-up", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const phoneViewport = { viewport: { value: "phone", isRotated: false } };
const takeBackDialogName = "Take back your decision?";
const notMe = "Not me";

async function openFoldSection(canvasElement: HTMLElement, name: RegExp) {
  const canvas = within(canvasElement);
  const page = within(canvasElement.ownerDocument.body);
  let scope = canvas;
  const openDialog = page.queryByRole("dialog", { name: "Details" });
  if (openDialog) {
    scope = within(openDialog);
  } else {
    const seeDetails = canvas.queryByRole("button", { name: "See details" });
    if (seeDetails) {
      await userEvent.click(seeDetails);
      scope = within(await page.findByRole("dialog", { name: "Details" }));
    }
  }
  const trigger = await scope.findByRole("button", { name });
  if (trigger.getAttribute("aria-expanded") !== "true") {
    await userEvent.click(trigger);
  }
  const panelId = trigger.getAttribute("aria-controls");
  const panel = panelId
    ? canvasElement.ownerDocument.getElementById(panelId)
    : null;
  if (panel) {
    await waitFor(async () => {
      await expect(panel).toBeVisible();
    });
  }
  return panel ? within(panel) : scope;
}

async function openEarlierVerdicts(canvasElement: HTMLElement) {
  return openFoldSection(canvasElement, /^Earlier verdicts(?:\s|\u00b7)+\d+$/u);
}

const takeBackStanding: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
  args,
}) => {
  const page = within(canvasElement.ownerDocument.body);
  let scope = canvas;
  if (args.phone) {
    await userEvent.click(
      await page.findByRole("button", { name: "See details" }),
    );
    scope = within(await page.findByRole("dialog"));
  }
  const button = await scope.findByRole("button", { name: notMe });
  const acceptance = args.state === "relayed-acceptance";
  const effects = acceptance
    ? relayedVerdicts.preview.acceptance
    : relayedVerdicts.preview.returned;
  await userEvent.click(button);
  let dialog = await page.findByRole("alertdialog", {
    name: takeBackDialogName,
  });
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
  await expect(button).toHaveFocus();
  await userEvent.click(button);
  dialog = await page.findByRole("alertdialog", { name: takeBackDialogName });
  for (const line of effects) await expect(dialog).toHaveTextContent(line);
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Take it back" }),
  );
  if (args.phone) {
    await expect(
      scope.getByText(acceptance ? "Done" : "To review", { exact: true }),
    ).toBeVisible();
  } else {
    await expect(
      canvas.getByText(acceptance ? "Done" : "To review", { exact: true }),
    ).toBeVisible();
  }
  await expect(
    scope.queryByRole("button", { name: notMe }),
  ).not.toBeInTheDocument();
  const rootForFolds = args.phone
    ? await page.findByRole("dialog")
    : canvasElement;
  const versions = await openFoldSection(
    rootForFolds,
    /^Earlier versions(?:\s|\u00b7)+\d+$/u,
  );
  await userEvent.click(versions.getByRole("button", { name: "Version 2" }));
  await waitFor(async () => {
    await expect(
      page.getByRole("button", {
        name: acceptance ? /Version 2.*Done/u : /Version 2.*To review/u,
      }),
    ).toBeVisible();
  });
  await userEvent.keyboard("{Escape}");
  const history = await openEarlierVerdicts(rootForFolds);
  const verdict = acceptance
    ? relayedVerdicts.acceptance
    : relayedVerdicts.returned;
  const row = history.getByRole("button", {
    name: `${verdict.words} · Version ${String(verdict.version)} · ${verdict.when} ${verdict.who} took it back`,
  });
  await expect(row).toBeVisible();
  await expect(history.queryByText(verdict.relayQuote)).not.toBeInTheDocument();
  await userEvent.click(row);
  await expect(history.getByText(verdict.relayQuote)).toBeVisible();
};

export const RelayedVerdict: Story = {
  name: "Returned · relayed verdict",
  args: { state: "relayed-verdict" },
  play: takeBackStanding,
};

export const RelayedVerdictPhone: Story = {
  ...RelayedVerdict,
  name: "Returned · relayed verdict on a phone",
  args: { state: "relayed-verdict", phone: true },
  globals: phoneViewport,
};

export const RelayedAcceptance: Story = {
  name: "Accepted · relayed verdict without a request",
  args: { state: "relayed-acceptance" },
  play: takeBackStanding,
};

export const RelayedAcceptancePhone: Story = {
  ...RelayedAcceptance,
  name: "Accepted · relayed verdict without a request on a phone",
  args: { state: "relayed-acceptance", phone: true },
  globals: phoneViewport,
};

export const RelayedEarlierVerdict: Story = {
  name: "Earlier relayed verdict",
  args: { state: "relayed-verdict-pair" },
  async play({ canvas, canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const history = await openEarlierVerdicts(canvasElement);
    await userEvent.click(history.getByRole("button", { name: notMe }));
    const dialog = await page.findByRole("alertdialog", {
      name: takeBackDialogName,
    });
    for (const line of relayedVerdicts.preview.earlier)
      await expect(dialog).toHaveTextContent(line);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Take it back" }),
    );
    await userEvent.click(
      history.getByRole("button", {
        name: /^Accepted · Version .* took it back/u,
      }),
    );
    await expect(
      history.getByText(relayedVerdicts.acceptance.relayQuote),
    ).toBeVisible();
    await expect(
      history.queryByRole("button", { name: notMe }),
    ).not.toBeInTheDocument();
    await userEvent.keyboard("{Escape}");
    await expect(canvas.getByText("Returned", { exact: true })).toBeVisible();
    await userEvent.click(await canvas.findByRole("button", { name: notMe }));
    const next = await page.findByRole("alertdialog", {
      name: takeBackDialogName,
    });
    for (const line of relayedVerdicts.preview.returned)
      await expect(next).toHaveTextContent(line);
    await userEvent.click(
      within(next).getByRole("button", { name: "Take it back" }),
    );
    await expect(canvas.getByText("To review", { exact: true })).toBeVisible();
  },
};

export const RelayedEarlierVerdictPhone: Story = {
  name: "Earlier relayed verdict on a phone",
  args: { state: "relayed-verdict-pair", phone: true },
  globals: phoneViewport,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "See details" }),
    );
    const detailsEl = await page.findByRole("dialog");
    const details = within(detailsEl);
    const history = await openEarlierVerdicts(detailsEl);
    await userEvent.click(history.getByRole("button", { name: notMe }));
    const dialog = await page.findByRole("alertdialog", {
      name: takeBackDialogName,
    });
    for (const line of relayedVerdicts.preview.earlier)
      await expect(dialog).toHaveTextContent(line);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Take it back" }),
    );
    await userEvent.click(
      history.getByRole("button", {
        name: /^Accepted · Version .* took it back/u,
      }),
    );
    await expect(
      history.getByText(relayedVerdicts.acceptance.relayQuote),
    ).toBeVisible();
    await expect(
      history.queryByRole("button", { name: notMe }),
    ).not.toBeInTheDocument();
    await userEvent.click(await details.findByRole("button", { name: notMe }));
    const next = await page.findByRole("alertdialog", {
      name: takeBackDialogName,
    });
    for (const line of relayedVerdicts.preview.returned)
      await expect(next).toHaveTextContent(line);
    await userEvent.click(
      within(next).getByRole("button", { name: "Take it back" }),
    );
    await expect(details.getByText("To review", { exact: true })).toBeVisible();
  },
};

export const RelayedVerdictsOtherReader: Story = {
  name: "Taken-back verdicts seen by another reader",
  args: { state: "relayed-verdict-reader" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const history = await openEarlierVerdicts(canvasElement);
    await userEvent.click(
      history.getByRole("button", {
        name: /^Accepted · Version .* took it back/u,
      }),
    );
    await userEvent.click(
      history.getByRole("button", {
        name: /^Returned · Version .* took it back/u,
      }),
    );
    await expect(
      history.getByText(relayedVerdicts.acceptance.relayQuote),
    ).toBeVisible();
    await expect(
      history.getByText(relayedVerdicts.returned.relayQuote),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: notMe }),
    ).not.toBeInTheDocument();
  },
};

export const RelayedVerdictsOtherReaderPhone: Story = {
  ...RelayedVerdictsOtherReader,
  name: "Taken-back verdicts seen by another reader on a phone",
  args: { state: "relayed-verdict-reader", phone: true },
  globals: phoneViewport,
};

export const RelayedVerdictHistory: Story = {
  name: "Returned · taken-back verdict in next attempt History",
  args: { state: "relayed-verdict" },
  play: async ({ canvasElement }) => {
    const activity = await openFoldSection(
      canvasElement,
      /^Activity(?:\s|\u00b7)+\d+$/i,
    );
    await expect(
      await activity.findByRole("heading", { name: "How it got here" }),
    ).toBeVisible();
    await userEvent.click(
      await activity.findByRole("button", { name: "Previous chapter" }),
    );
    await userEvent.click(
      await activity.findByRole("button", {
        name: /^Returned · Version \d+ · Nov 20 Elena Ortiz took it back$/u,
      }),
    );
    await waitFor(async () => {
      await expect(
        activity.getByText(/Hold off until answer 9 links the sheet/),
      ).toBeVisible();
    });
  },
};

export const RelayedVerdictHistoryPhone: Story = {
  ...RelayedVerdictHistory,
  name: "Returned · taken-back verdict in next attempt History on a phone",
  args: { state: "relayed-verdict", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Task not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Task not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access" },
};

export const NoAccessPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = {
  name: "Offline · saved task",
  args: { state: "offline" },
};

export const OfflinePhone: Story = {
  name: "Offline · saved task on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case · 24 files and 40 Tested items",
  args: { state: "worst" },
};

export const WorstCasePhone: Story = {
  name: "Worst case · 24 files and 40 Tested items on a phone",
  args: { state: "worst", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = {
  name: "Worst case · no files or details",
  args: { state: "empty" },
};

export const EmptyPhone: Story = {
  name: "Worst case · no files or details on a phone",
  args: { state: "empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotInForce: Story = {
  name: "Working · goal not in force",
  args: { state: "not-in-force" },
};

export const NotInForcePhone: Story = {
  name: "Working · goal not in force on a phone",
  args: { state: "not-in-force", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TaskLinkCopyRefused: Story = {
  name: "Task link copy refused",
  args: { state: "review" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", {
        name: "More for \u2068Crew FAQ and emails\u2069",
      }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy task link" }),
    );
    await expect(
      await page.findByLabelText("Task link to copy by hand"),
    ).toHaveTextContent(/\/rowanfield\/crew\/tasks\/T-19/u);
  },
};

function copyTaskPrompt(
  button: string | RegExp,
  fallback: string,
  value: RegExp,
): NonNullable<Story["play"]> {
  return async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: button }));
    await expect(await page.findByLabelText(fallback)).toHaveTextContent(value);
  };
}

const retryClipboard = trackClipboardRefusal();

export const RetryPromptCopyRefused: Story = {
  name: "Retry prompt copy refused",
  args: { state: "failed" },
  beforeEach: retryClipboard.beforeEach,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const prompt = /Start a new task linked to/u;
    const manual = "Task prompt to copy by hand";
    await userEvent.click(
      await page.findByRole("button", { name: /^More for/u }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Show the prompt" }),
    );
    const dialog = within(await page.findByRole("dialog"));
    const original = dialog.getByText(prompt).textContent;
    await waitFor(async () => {
      await expect(dialog.getByText(prompt)).toBeVisible();
    });
    await userEvent.click(dialog.getByRole("button", { name: "Close" }));
    await waitFor(async () => {
      await expect(page.queryByRole("dialog")).not.toBeInTheDocument();
    });
    await expect(retryClipboard.writes).toEqual([]);

    await userEvent.click(page.getByRole("button", { name: "Copy prompt" }));
    const fallback = await page.findByLabelText(manual);
    await expect(fallback.textContent).toBe(original);
    await expect(retryClipboard.writes).toEqual([original]);
  },
};

export const QuietPromptCopyRefused: Story = {
  name: "Continue prompt copy refused",
  args: { state: "working-quiet" },
  beforeEach: refuseClipboard,
  play: copyTaskPrompt(
    /Copy a prompt for/u,
    "Continue prompt to copy by hand",
    /Continue T-46/u,
  ),
};

export const QuietDockCopyRefused: Story = {
  name: "Phone continue prompt copy refused",
  args: { state: "working-quiet", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  beforeEach: refuseClipboard,
  play: copyTaskPrompt(
    "Copy prompt",
    "Continue prompt to copy by hand",
    /Continue T-46/u,
  ),
};

export const CanceledFollowUpCopyRefused: Story = {
  name: "Task follow-up prompt copy refused",
  args: { state: "canceled" },
  beforeEach: refuseClipboard,
  play: copyTaskPrompt(
    "Copy a prompt to start a follow-up",
    "Follow-up prompt to copy by hand",
    /Start a new task linked to T-33/u,
  ),
};

export const StopTaskPromptCopyRefused: Story = {
  name: "Task stop prompt copy refused",
  args: { state: "working-sponsor" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^More for /u }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: /^Stop prompt for /u }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Copy stop prompt" }),
    );
    await expect(
      canvasElement.ownerDocument.getSelection()?.toString(),
    ).toMatch(/stop|finish/iu);
  },
};

export const ReturnedTaskPromptCopyRefused: Story = {
  name: "Returned task next-attempt prompt copy refused",
  args: { state: "returned-agent-gone" },
  beforeEach: refuseClipboard,
  play: copyTaskPrompt(
    "Copy prompt",
    "Next-attempt prompt to copy by hand",
    /Take the next attempt on T-19:.*Reason: Link the plan sheet/u,
  ),
};

const crewTask = routePath("task", {
  namespace: world.org.slug,
  space: "crew",
  key: "T-19",
});

function AddressedCrewReview({
  href = crewTask + "?view=review&v=2&request=R-35",
  phone = false,
}: {
  href?: string;
  phone?: boolean;
}) {
  const session = useSpaceStorySession();
  const results = session.members.state?.results[crewTask]?.[2];
  const decision = results?.decision;
  return (
    <>
      <SpaceStoryDestination
        href={href}
        phone={phone}
        session={session}
        signedIn={sampleReader(sharedFrame.viewer, undefined, "crew")}
        navigate={() => undefined}
        onBack={() => undefined}
      />
      <output aria-label="Recorded Task review">
        {decision
          ? [
              crewTask,
              "version 2",
              decision.actor,
              decision.verdict,
              decision.details?.reasonChoice,
              decision.details?.reasonText,
              decision.reason,
            ]
              .filter(Boolean)
              .join(" · ")
          : "No Task review recorded"}
      </output>
      <output aria-label="Recorded Task verdict count">
        {Number(!!decision) +
          (results?.priorVerdicts?.filter(
            ({ verdict }) => verdict === "declined",
          ).length ?? 0)}
      </output>
    </>
  );
}

type TaskPlay = Parameters<NonNullable<Story["play"]>>[0];

async function taskDecline(
  { canvasElement, userEvent }: TaskPlay,
  reason: string,
) {
  const page = within(canvasElement.ownerDocument.body);
  await expect(
    await page.findByRole("heading", { name: "Crew FAQ and emails" }),
  ).toBeVisible();
  if (!page.queryByRole("radio", { name: "Decline" })) {
    const review = page.queryByRole("button", { name: "Review" });
    if (review) {
      await userEvent.click(review);
    } else {
      await userEvent.click(
        page.getByRole("button", {
          name: "More for \u2068Crew FAQ and emails\u2069",
        }),
      );
      await userEvent.click(
        await page.findByRole("menuitem", { name: "Review" }),
      );
    }
  }
  await userEvent.click(await page.findByRole("radio", { name: "Decline" }));
  const chip = reason === "Duplicate of T-n" ? "Duplicate of…" : reason;
  await userEvent.click(await page.findByRole("button", { name: chip }));
  return page;
}

export const TaskDeclineReason: Story = {
  ...Decline,
  name: "The Task page records the chosen decline reason",
  async play(context) {
    const page = await taskDecline(context, "Wrong approach");
    await context.userEvent.click(
      page.getByRole("button", { name: "Decline" }),
    );
    await expect(
      await page.findByText("Declined", { exact: true }),
    ).toBeVisible();
    const details = await openFoldSection(context.canvasElement, /^Details$/u);
    await expect(
      details.getByText("Wrong approach", { exact: true }),
    ).toBeVisible();
  },
};

export const TaskDeclineDuplicate: Story = {
  name: "The linked Task review accepts only a different Task in this space",
  render: () => <AddressedCrewReview />,
  async play(context) {
    const { userEvent } = context;
    const page = await taskDecline(context, "Duplicate of T-n");
    const reviewDialog = within(await page.findByRole("dialog"));
    const duplicate = await reviewDialog.findByRole("textbox", {
      name: "Duplicate task key",
    });
    const commit = () =>
      reviewDialog.getByRole("button", {
        name: "Decline",
      });
    const receipt = page.getByLabelText("Recorded Task review");
    await userEvent.type(duplicate, "T-19");
    await expect(commit()).toBeDisabled();
    await userEvent.clear(duplicate);
    await userEvent.type(duplicate, "T-47");
    await userEvent.click(commit());
    await expect(
      await reviewDialog.findByText(
        "Choose a reason and enter another task in this space for a duplicate.",
      ),
    ).toBeVisible();
    await expect(receipt).toHaveTextContent("No Task review recorded");
    await userEvent.clear(duplicate);
    await userEvent.type(duplicate, "T-22");
    await userEvent.click(commit());
    await expect(receipt).toHaveTextContent(
      crewTask +
        " · version 2 · Elena Ortiz · declined · duplicate · T-22 · Duplicate of T-22",
    );
    await expect(
      page.getByLabelText("Recorded Task verdict count"),
    ).toHaveTextContent(/^1$/u);
  },
};

export const LinkedTaskDeclineReason: Story = {
  name: "The linked Task review records its ordinary decline reason",
  render: () => <AddressedCrewReview />,
  async play(context) {
    const page = await taskDecline(context, "Wrong approach");
    await context.userEvent.click(
      page.getByRole("button", { name: "Decline" }),
    );
    await expect(page.getByLabelText("Recorded Task review")).toHaveTextContent(
      crewTask +
        " · version 2 · Elena Ortiz · declined · wrong_approach · Wrong approach",
    );
    await expect(
      page.getByLabelText("Recorded Task verdict count"),
    ).toHaveTextContent(/^1$/u);
  },
};

export const LinkedTaskReviewPhone: Story = {
  name: "Phone · a Review link opens the review sheet",
  render: () => <AddressedCrewReview phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("dialog", { name: "Review version 2" }),
    ).toBeVisible();
    await expect(page.getByRole("radio", { name: "Decline" })).toBeVisible();
  },
};

const nonmatchingCrewReviews = [
  ["An unrelated request", crewTask + "?view=review&v=2&request=R-32"],
  ["An older version", crewTask + "?view=review&v=1&request=R-35"],
  [
    "A Task in a different space",
    routePath("task", {
      namespace: world.org.slug,
      space: "research",
      key: "T-47",
    }) + "?view=review&request=R-35",
  ],
] as const;

function NonmatchingCrewReview() {
  const [href, setHref] = useState<string>(nonmatchingCrewReviews[0][1]);
  return (
    <>
      {nonmatchingCrewReviews.map(([label, address]) => (
        <Button
          key={label}
          onClick={() => {
            setHref(address);
          }}
        >
          {label}
        </Button>
      ))}
      <AddressedCrewReview href={href} />
    </>
  );
}

export const TaskReviewWrongSubject: Story = {
  name: "A Task review stays bound to its request, version and space",
  render: () => <NonmatchingCrewReview />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    for (const [label] of nonmatchingCrewReviews) {
      await userEvent.click(page.getByRole("button", { name: label }));
      await expect(
        await page.findByRole("heading", {
          name:
            label === "A Task in a different space"
              ? /^Interview follow-up/u
              : "Crew FAQ and emails",
        }),
      ).toBeVisible();
      await expect(
        page.queryByRole("button", {
          name: /^Looks good|^Accept version|^Decline…/u,
        }),
      ).not.toBeInTheDocument();
      await expect(
        page.getByLabelText("Recorded Task verdict count"),
      ).toHaveTextContent(/^0$/u);
    }
  },
};

const noop = () => {};

type DecisionFailureScenario =
  "outage" | "conflict" | "beaten" | "withdrawn" | "permission";

function StoryAppFrame({
  spaceId,
  title,
  hideDesktopHeader = false,
  children,
}: {
  spaceId: string;
  title: string;
  hideDesktopHeader?: boolean;
  children: React.ReactNode;
}) {
  const space = sharedFrame.spaces.find(({ id }) => id === spaceId);
  const spaceHref =
    space?.href ?? routePath("namespace", { namespace: world.org.slug });
  return (
    <SampleAppFrame
      {...sharedFrame}
      area="spaces"
      section="tasks"
      spaceId={spaceId}
      hideDesktopHeader={hideDesktopHeader}
      scrollPhoneWorkspace
      phonePage="full"
      breadcrumb={{
        ancestors: [
          { label: space?.name ?? "Crew", href: spaceHref },
          { label: "Tasks", href: `${spaceHref}/tasks` },
        ],
        current: title,
      }}
      onNavigate={noop}
      onSearchSelect={noop}
      onCreateSpace={noop}
      singleKeyShortcuts={false}
      onSingleKeyShortcutsChange={noop}
      onSignOut={noop}
    >
      {children}
    </SampleAppFrame>
  );
}

async function expectHeldAnswer(
  page: {
    findByText: (
      matcher: (content: string, element: Element | null) => boolean,
    ) => Promise<HTMLElement>;
  },
  answer: string,
) {
  await expect(
    await page.findByText(
      (_, node) =>
        node?.tagName === "P" &&
        node.textContent.includes(`Answered ${answer}`),
    ),
  ).toBeVisible();
}

function DecisionHarness({
  mode,
  phone = false,
  initialOpen = false,
  failOnce = false,
  failureScenario,
  initialHeld = false,
  readOnly = false,
}: {
  mode: "question" | "deploy-approval";
  phone?: boolean;
  initialOpen?: boolean;
  failOnce?: boolean;
  failureScenario?: DecisionFailureScenario;
  initialHeld?: boolean;
  readOnly?: boolean;
}) {
  const sample = taskSample(
    mode === "question" ? "waiting" : "approval",
    phone,
    false,
    false,
    [],
  );
  const [decisionOpen, setDecisionOpen] = useState(initialOpen);
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>(sample.tab);
  const [resolvedState, setResolvedState] = useState<{
    word: string;
    status: Scene["status"];
    tone: "wait" | "live" | "quiet";
    why: string;
    askGone?: boolean;
    permissionLost?: boolean;
  }>();
  const askBase = sample.scene.ask;
  const [answerRecord, setAnswerRecord] = useState<AnswerRecord | null>(() =>
    initialHeld && askBase
      ? {
          id: askBase.id,
          taskId: askBase.taskId,
          spaceId: askBase.spaceId,
          requestVersion: askBase.version ?? 1,
          optionId: "2",
          words: "Dec 12",
          date: "just now",
          due: Date.now() + 8_000,
          channel: "on the web",
        }
      : null,
  );
  const answerFailed = useRef(false);
  const undoFailed = useRef(false);
  const declineFailed = useRef(false);
  const approveFailed = useRef(false);
  const effectiveReadOnly = readOnly || Boolean(resolvedState?.permissionLost);
  const baseScene =
    mode === "deploy-approval"
      ? {
          ...sample.scene,
          id: "T-94",
          key: "T-94",
          title: "Deploy orders-worker 2026.12.4",
          viewer: readOnly ? sample.scene.viewer : "Elena Ortiz",
          why: effectiveReadOnly
            ? "Waiting on Miles Carter for approval"
            : "Waiting on you for approval",
          facts: [
            {
              id: "goal",
              label: "Goal",
              value: "Production deploys",
              href: sample.scene.facts[0]?.href,
              figure: "off" as const,
            },
            {
              id: "agent",
              label: "Agent",
              value: sample.scene.agent,
              who: sample.scene.agent,
              harness: sample.scene.harness,
            },
          ],
        }
      : sample.scene;
  const ask = resolvedState?.askGone
    ? undefined
    : mode === "deploy-approval" && sample.scene.ask
      ? {
          ...sample.scene.ask,
          taskId: "T-94",
          version: effectiveReadOnly
            ? undefined
            : (sample.scene.ask.version ?? 1),
          forReader: !readOnly,
          canDecide: !effectiveReadOnly,
          answerer: readOnly ? "Miles Carter" : "Elena Ortiz",
          title: "Deploy orders-worker 2026.12.4 to production?",
          short: "Approve deploy",
          meanwhile: "Canary instances remain paused until this clears.",
          approval: {
            decisions: effectiveReadOnly
              ? []
              : sample.scene.ask.approval?.decisions,
            values: [
              { name: "Service", value: "orders-worker" },
              { name: "Environment", value: "production" },
              { name: "Version", value: "2026.12.4" },
              { name: "Region", value: "us-east-1" },
              {
                name: "Rollback",
                value: "Revert release on failed health check",
              },
            ],
            preview: ["Roll out 2 canary instances before full cutover"],
            gate: "Production deploy",
            goal: "",
            goalHref: "",
          },
        }
      : sample.scene.ask
        ? {
            ...sample.scene.ask,
            version: effectiveReadOnly
              ? undefined
              : (sample.scene.ask.version ?? 1),
            forReader: !readOnly,
            canDecide: !effectiveReadOnly,
          }
        : undefined;
  const content =
    mode === "deploy-approval" && sample.content.now
      ? {
          ...sample.content,
          now: {
            ...sample.content.now,
            headline: "Staging orders-worker 2026.12.4.",
          },
        }
      : sample.content;
  const scene = {
    ...baseScene,
    ...(resolvedState
      ? {
          word: resolvedState.word,
          status: resolvedState.status,
          tone: resolvedState.tone,
          why: resolvedState.why,
        }
      : {}),
    ask,
  };

  return (
    <StoryAppFrame spaceId={scene.spaceId} title={scene.title}>
      <TaskPageView
        {...sample}
        content={content}
        availability={
          resolvedState?.permissionLost ? "read-only" : sample.availability
        }
        canAnswer={!effectiveReadOnly}
        unavailableReason={
          resolvedState?.permissionLost
            ? "You need contributor access in Crew to answer requests."
            : undefined
        }
        scene={scene}
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        webBase="https://lorebay.example"
        namespace={world.org.slug}
        spaceId={scene.spaceId}
        spaceSlug={scene.space}
        taskId={scene.id}
        taskKey={scene.key}
        earlierVerdicts={[]}
        reviewers={[]}
        latestVersion={sample.version}
        tab={tab}
        onTabChange={setTab}
        previewFile={null}
        onPreviewFileChange={noop}
        onResultFileChange={noop}
        onVersionChange={noop}
        onChapterChange={noop}
        decisionOpen={decisionOpen}
        onDecisionOpenChange={setDecisionOpen}
        dialog={null}
        onDialogChange={noop}
        onStepUpChange={noop}
        navigate={noop}
        onRetry={noop}
        onLatest={noop}
        onVerdict={() => false}
        onReview={noop}
        onTest={noop}
        onCancel={noop}
        answerRecord={answerRecord}
        undoable={answerRecord?.due !== undefined}
        onAnswer={async (
          targetAsk,
          input,
          channel,
        ): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          if (failureScenario === "outage") {
            return {
              ok: false,
              code: "unavailable",
              error: "Temporary outage. Try again.",
            };
          }
          if (failureScenario === "withdrawn") {
            setDecisionOpen(false);
            setResolvedState({
              word: "Canceled",
              status: "canceled",
              tone: "quiet",
              why: "Withdrawn by Harbor",
              askGone: true,
            });
            return {
              ok: false,
              code: "request.withdrawn",
              error:
                "Nothing new was recorded. That request was withdrawn by Harbor.",
            };
          }
          if (failureScenario === "permission") {
            setDecisionOpen(false);
            setResolvedState({
              word: "Waiting",
              status: "waiting",
              tone: "wait",
              why: baseScene.why,
              permissionLost: true,
            });
            return {
              ok: false,
              code: "access.denied",
              error: "Only contributors in this space can answer requests.",
            };
          }
          if (failureScenario === "beaten") {
            setDecisionOpen(false);
            setResolvedState({
              word: "Working",
              status: "working",
              tone: "live",
              why: "Harbor has your answer",
              askGone: true,
            });
            return {
              ok: false,
              code: "request.already_decided",
              error: "Already answered by you in chat at 10:24 AM.",
            };
          }
          if (failOnce && !answerFailed.current) {
            answerFailed.current = true;
            return { ok: false, error: "Temporary outage. Try again." };
          }
          const optionId = "optionId" in input ? input.optionId : undefined;
          const words =
            "text" in input
              ? input.text.trim()
              : (targetAsk.options?.find(({ id }) => id === optionId)?.label ??
                "");
          setAnswerRecord({
            id: targetAsk.id,
            taskId: targetAsk.taskId,
            spaceId: targetAsk.spaceId,
            requestVersion: targetAsk.version,
            optionId,
            words,
            date: "just now",
            due: "hold" in input ? Date.now() + 10_000 : undefined,
            channel,
          });
          return { ok: true };
        }}
        onUndoAnswer={async (): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          if (failOnce && !undoFailed.current) {
            undoFailed.current = true;
            return { ok: false, error: "Could not undo right now." };
          }
          setAnswerRecord(null);
          return { ok: true };
        }}
        onApproval={async (
          targetAsk,
          decision,
        ): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          if (failureScenario === "conflict") {
            setDecisionOpen(false);
            setResolvedState({
              word: "Working",
              status: "working",
              tone: "live",
              why: "Already declined by Miles Carter on the web",
              askGone: true,
            });
            return {
              ok: false,
              code: "request.already_decided",
              error:
                "Nothing new was recorded. That approval was already declined by Miles Carter on the web.",
            };
          }
          if (failOnce) {
            if (
              decision.operation === "decline_request" &&
              !declineFailed.current
            ) {
              declineFailed.current = true;
              return { ok: false, error: "Could not save decline." };
            }
            if (
              decision.operation === "approve_request" &&
              !approveFailed.current
            ) {
              approveFailed.current = true;
              return { ok: false, error: "Could not save approval." };
            }
          }
          setAnswerRecord({
            id: targetAsk.id,
            taskId: targetAsk.taskId,
            spaceId: targetAsk.spaceId,
            requestVersion: decision.version,
            words:
              decision.operation === "approve_request"
                ? "Approved"
                : "Declined",
            reason:
              decision.operation === "decline_request"
                ? decision.reason?.trim() || undefined
                : undefined,
            date: "just now",
            channel: "on the web",
          });
          return { ok: true };
        }}
      />
    </StoryAppFrame>
  );
}

const deployFields = [
  ["Service", "orders-worker"],
  ["Environment", "production"],
  ["Version", "2026.12.4"],
  ["Region", "us-east-1"],
  ["Rollback", "Revert release on failed health check"],
] as const;

export const DeployApproval: Story = {
  name: "Approval · arbitrary named evidence",
  render: () => <DecisionHarness mode="deploy-approval" />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    for (const [label, value] of deployFields) {
      await expect(await page.findByText(label)).toBeVisible();
      await expect(page.getByText(value)).toBeVisible();
    }
    await expect(
      page.getByText("Roll out 2 canary instances before full cutover"),
    ).toBeVisible();
  },
};

export const DeployApprovalPhone: Story = {
  name: "Approval · arbitrary named evidence on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DecisionHarness mode="deploy-approval" phone />,
  async play({ canvasElement }) {
    const view = within(canvasElement);
    for (const [label, value] of deployFields) {
      await expect(await view.findByText(label)).toBeVisible();
      await expect(view.getByText(value)).toBeVisible();
    }
  },
};

export const ControlledPhoneDecisionSheet: Story = {
  name: "Phone · controlled decision sheet opens from dock",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DecisionHarness mode="question" phone />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const trigger = await page.findByRole("button", { name: "More answers" });
    await expect(page.queryByRole("dialog")).not.toBeInTheDocument();
    await userEvent.click(trigger);
    const sheet = await page.findByRole("dialog");
    await expect(sheet).toContainElement(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
  },
};

export const QuestionRetryOnFailure: Story = {
  name: "Waiting · question and undo recover after failure",
  render: () => <DecisionHarness mode="question" failOnce />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    const pick = await page.findByRole("button", { name: /^Dec 12/u });
    await userEvent.click(pick);
    await expect(
      await view.findByText("Temporary outage. Try again."),
    ).toBeVisible();
    await userEvent.click(pick);
    await expectHeldAnswer(page, "Dec 12");
    const undo = await page.findByRole("button", { name: "Undo" });
    await userEvent.click(undo);
    await expect(
      await view.findByText("Could not undo right now."),
    ).toBeVisible();
    await userEvent.click(undo);
    await waitFor(async () => {
      await expect(
        page.queryByRole("button", { name: "Undo" }),
      ).not.toBeInTheDocument();
    });
  },
};

export const ApprovalRetryOnFailure: Story = {
  name: "Approval · guards release and preserve reason on failure",
  render: () => <DecisionHarness mode="deploy-approval" failOnce />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Decline…" }),
    );
    const reason = await page.findByRole("textbox", { name: "Why decline?" });
    await userEvent.type(reason, "Check rollback notes");
    const submitDecline = page.getByRole("button", {
      name: "Decline approval",
    });
    await userEvent.click(submitDecline);
    await expect(
      await view.findByText("Could not save decline."),
    ).toBeVisible();
    await expect(reason).toHaveValue("Check rollback notes");
    await expect(submitDecline).toBeEnabled();
    await userEvent.click(page.getByRole("button", { name: "Back" }));
    const approve = page.getByRole("button", { name: "Approve" });
    await userEvent.click(approve);
    await expect(
      await view.findByText("Could not save approval."),
    ).toBeVisible();
    await userEvent.click(await page.findByRole("button", { name: "Approve" }));
    await expect(await page.findByText(/Approved · you/u)).toBeVisible();
  },
};

function MultiHoldHarness({
  phone = false,
  versionConflict = false,
  initialIndex = 0,
  initialOpen = false,
}: {
  phone?: boolean;
  versionConflict?: boolean;
  initialIndex?: number;
  initialOpen?: boolean;
}) {
  const questionSample = taskSample("waiting", phone, false, false, []);
  const approvalSample = taskSample("approval", phone, false, false, []);
  const [decisionOpen, setDecisionOpen] = useState(initialOpen);
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>(questionSample.tab);
  const [index, setIndex] = useState(initialIndex);
  const [questionVersion, setQuestionVersion] = useState(1);
  const [openHolds, setOpenHolds] = useState(["R-32", "R-34"]);
  const [answersById, setAnswersById] = useState<Record<string, AnswerRecord>>(
    {},
  );
  const conflictRaised = useRef(false);

  const firstQuestion = questionSample.scene.ask
    ? {
        ...questionSample.scene.ask,
        id: "R-32",
        version: questionVersion,
        forReader: true,
        canDecide: true,
        title:
          questionVersion > 1
            ? "Send launch email on Dec 12 or hold for Dec 14?"
            : questionSample.scene.ask.title,
        options:
          questionVersion > 1
            ? [
                { id: "2", label: "Dec 12", recommended: true },
                { id: "hold14", label: "Hold for Dec 14" },
              ]
            : questionSample.scene.ask.options,
      }
    : undefined;
  const secondApproval = approvalSample.scene.ask
    ? {
        ...approvalSample.scene.ask,
        id: "R-34",
        taskId: questionSample.scene.id,
        spaceId: questionSample.scene.spaceId,
        version: 1,
        forReader: true,
        canDecide: true,
        who: "Harbor",
        harness: questionSample.scene.harness,
        age: "4 h",
        title: "Send launch notice to 4,200 Starter subscribers?",
        short: "Send launch notice?",
        meanwhile: "Queued the campaign template in Mailroom.",
        approval: {
          decisions: approvalSample.scene.ask.approval?.decisions,
          values: [
            { name: "Audience", value: "Starter customers (4,200)" },
            { name: "Send window", value: "Dec 12, 9:00 AM ET" },
            {
              name: "Rollback plan",
              value:
                "Pause delivery automatically if bounce rate exceeds 2% in the first batch",
            },
          ],
          goal: "",
          goalHref: "",
        },
      }
    : undefined;

  const visibleHolds = [firstQuestion, secondApproval].filter(
    (item): item is NonNullable<typeof item> =>
      Boolean(item && openHolds.includes(item.id)),
  );
  const currentAsk =
    visibleHolds[Math.min(index, Math.max(0, visibleHolds.length - 1))];
  const currentAnswer = currentAsk
    ? (answersById[currentAsk.id] ?? null)
    : null;
  const holdLabel =
    currentAsk?.id === "R-34"
      ? "R-34 · Approval · Asked 4 hours ago"
      : currentAsk
        ? "R-32 · Question · Asked 14 hours ago"
        : undefined;
  const more = visibleHolds.length - 1;
  const why = holdLabel
    ? more > 0
      ? `${holdLabel} · ${String(more)} more ${more === 1 ? "request" : "requests"} waiting`
      : holdLabel
    : "Resumed after all requests resolved";

  return (
    <StoryAppFrame
      spaceId={questionSample.scene.spaceId}
      title={questionSample.scene.title}
    >
      <TaskPageView
        {...questionSample}
        scene={{
          ...questionSample.scene,
          ask: currentAsk,
          word: visibleHolds.length > 0 ? "Waiting" : "Working",
          tone: visibleHolds.length > 0 ? "wait" : "live",
          why,
        }}
        navigation={sampleNavigation(sharedFrame, undefined, true)}
        webBase="https://lorebay.example"
        namespace={world.org.slug}
        spaceId={questionSample.scene.spaceId}
        spaceSlug={questionSample.scene.space}
        taskId={questionSample.scene.id}
        taskKey={questionSample.scene.key}
        earlierVerdicts={[]}
        reviewers={[]}
        latestVersion={questionSample.version}
        tab={tab}
        onTabChange={setTab}
        previewFile={null}
        onPreviewFileChange={noop}
        onResultFileChange={noop}
        onVersionChange={noop}
        onChapterChange={noop}
        decisionOpen={decisionOpen}
        onDecisionOpenChange={setDecisionOpen}
        dialog={null}
        onDialogChange={noop}
        onStepUpChange={noop}
        navigate={noop}
        onRetry={noop}
        onLatest={noop}
        onVerdict={() => false}
        onReview={noop}
        onTest={noop}
        onCancel={noop}
        answerRecord={currentAnswer}
        undoable={currentAnswer?.due !== undefined}
        requestPager={
          visibleHolds.length > 1
            ? {
                position: (index % visibleHolds.length) + 1,
                total: visibleHolds.length,
                onPrevious: () => {
                  setIndex(
                    (current) =>
                      (current + visibleHolds.length - 1) % visibleHolds.length,
                  );
                },
                onNext: () => {
                  setIndex((current) => (current + 1) % visibleHolds.length);
                },
              }
            : undefined
        }
        onAnswer={async (ask, input, channel): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          if (versionConflict && !conflictRaised.current) {
            conflictRaised.current = true;
            setQuestionVersion((v) => v + 1);
            return {
              ok: false,
              code: "request.version_changed",
              error:
                "That request changed while you were reading it. Review the latest details and try again.",
            };
          }
          const optionId = "optionId" in input ? input.optionId : undefined;
          const words =
            "text" in input
              ? input.text.trim()
              : (ask.options?.find(({ id }) => id === optionId)?.label ?? "");
          if ("hold" in input) {
            setAnswersById((current) => ({
              ...current,
              [ask.id]: {
                id: ask.id,
                taskId: ask.taskId,
                spaceId: ask.spaceId,
                requestVersion: ask.version,
                optionId,
                words,
                date: "just now",
                due: Date.now() + 10_000,
                channel,
              },
            }));
          } else {
            setAnswersById((current) =>
              Object.fromEntries(
                Object.entries(current).filter(([key]) => key !== ask.id),
              ),
            );
            setOpenHolds((current) => current.filter((id) => id !== ask.id));
            setIndex(0);
          }
          return { ok: true };
        }}
        onUndoAnswer={async (targetAsk): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          setAnswersById((current) =>
            Object.fromEntries(
              Object.entries(current).filter(([key]) => key !== targetAsk.id),
            ),
          );
          return { ok: true };
        }}
        onApproval={async (targetAsk): Promise<TaskRequestOutcome> => {
          await Promise.resolve();
          setAnswersById((current) =>
            Object.fromEntries(
              Object.entries(current).filter(([key]) => key !== targetAsk.id),
            ),
          );
          setOpenHolds((current) =>
            current.filter((id) => id !== targetAsk.id),
          );
          setIndex(0);
          return { ok: true };
        }}
      />
    </StoryAppFrame>
  );
}

export const MultiHoldDefault: Story = {
  name: "Waiting · multiple holds with pager",
  render: () => <MultiHoldHarness />,
};

export const MultiHoldPager: Story = {
  name: "Waiting · page between Question and Approval on one task",
  render: () => <MultiHoldHarness />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByText("1 of 2")).toBeVisible();
    await userEvent.click(
      await page.findByRole("button", { name: "Next request" }),
    );
    await expect(await page.findByText("2 of 2")).toBeVisible();
    await expect(
      await page.findByText("Starter customers (4,200)"),
    ).toBeVisible();
    await userEvent.click(
      await page.findByRole("button", { name: "Previous request" }),
    );
    await expect(await page.findByText("1 of 2")).toBeVisible();
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expectHeldAnswer(page, "Dec 12");
    await userEvent.click(await page.findByRole("button", { name: "Undo" }));
    await userEvent.click(
      await page.findByRole("button", { name: /Write another answer/u }),
    );
    await userEvent.type(
      await page.findByRole("textbox"),
      "Send Starter email on Dec 12 with canary checks.",
    );
    await userEvent.click(await page.findByRole("button", { name: "Send" }));
    await expect(
      await view.findByRole("button", { name: "Approve" }),
    ).toBeVisible();
  },
};

export const MultiHoldPagerPhone: Story = {
  name: "Waiting · page between Question and Approval on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MultiHoldHarness phone initialOpen />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(await page.findByRole("dialog"));
    await expect(await sheet.findByText("1 of 2")).toBeVisible();
    await userEvent.click(
      await sheet.findByRole("button", { name: "Next request" }),
    );
    await expect(await sheet.findByText("2 of 2")).toBeVisible();
    await expect(
      await sheet.findByText("Starter customers (4,200)"),
    ).toBeVisible();
  },
};

export const MultiHoldApprovalHold: Story = {
  name: "Waiting · second hold opens Approval",
  render: () => <MultiHoldHarness initialIndex={1} />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByText("2 of 2")).toBeVisible();
    await expect(
      await page.findByText("Starter customers (4,200)"),
    ).toBeVisible();
  },
};

export const MultiHoldApprovalHoldPhone: Story = {
  name: "Waiting · second hold opens Approval on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <MultiHoldHarness phone initialIndex={1} initialOpen />,
};

export const QuestionHeldReload: Story = {
  name: "Waiting · active 10s Undo bar after reload",
  render: () => <DecisionHarness mode="question" initialHeld />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expectHeldAnswer(page, "Dec 12");
    await expect(
      await page.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
  },
};

export const QuestionHeldReloadPhone: Story = {
  name: "Waiting · active 10s Undo bar on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness mode="question" phone initialHeld initialOpen />
  ),
};

export const QuestionConflictRefusal: Story = {
  name: "Waiting · version conflict refreshes question details",
  render: () => <MultiHoldHarness versionConflict />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(
      await page.findByText(
        "That request changed while you were reading it. Review the latest details and try again.",
      ),
    ).toBeVisible();
    await expect(
      await page.findByText(/Send launch email on Dec 12 or hold for Dec 14/u),
    ).toBeVisible();
    await expect(
      await page.findByRole("button", { name: /^Hold for Dec 14/u }),
    ).toBeVisible();
  },
};

export const QuestionCustomAnswerError: Story = {
  name: "Waiting · custom answer keeps draft when server fails",
  render: () => <DecisionHarness mode="question" failureScenario="outage" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Write another answer/u }),
    );
    const box = await page.findByRole("textbox");
    await userEvent.type(box, "Hold launch until support sign-off clears.");
    await userEvent.click(await page.findByRole("button", { name: "Send" }));
    await expect(
      await page.findByText("Temporary outage. Try again."),
    ).toBeVisible();
    await expect(box).toHaveValue("Hold launch until support sign-off clears.");
  },
};

export const QuestionCustomAnswerErrorPhone: Story = {
  name: "Waiting · custom answer keeps draft on a phone when server fails",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness
      mode="question"
      phone
      initialOpen
      failureScenario="outage"
    />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(await page.findByRole("dialog"));
    await userEvent.click(
      await sheet.findByRole("button", { name: /Write another answer/u }),
    );
    const box = await sheet.findByRole("textbox");
    await userEvent.type(box, "Hold launch until support sign-off clears.");
    await userEvent.click(await sheet.findByRole("button", { name: "Send" }));
    await expect(
      await sheet.findByText("Temporary outage. Try again."),
    ).toBeVisible();
    await expect(box).toHaveValue("Hold launch until support sign-off clears.");
  },
};

export const DeployApprovalDecline: Story = {
  name: "Approval · decline with reason",
  render: () => <DecisionHarness mode="deploy-approval" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Decline…" }),
    );
    const box = await page.findByRole("textbox", { name: "Why decline?" });
    await userEvent.type(box, "Wait until database migration finishes.");
    await userEvent.click(
      await page.findByRole("button", { name: "Decline approval" }),
    );
    await expect(
      await page.findByText(/Declined · you · just now/u),
    ).toBeVisible();
    await expect(
      await page.findByText("Wait until database migration finishes."),
    ).toBeVisible();
  },
};

export const DeployApprovalDeclinePhone: Story = {
  name: "Approval · decline with reason on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DecisionHarness mode="deploy-approval" phone initialOpen />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(await page.findByRole("dialog"));
    await userEvent.click(
      await sheet.findByRole("button", { name: "Decline…" }),
    );
    const box = await sheet.findByRole("textbox", { name: "Why decline?" });
    await userEvent.type(box, "Wait until database migration finishes.");
    await userEvent.click(
      await sheet.findByRole("button", { name: "Decline approval" }),
    );
    await expect(
      await sheet.findByText(/Declined · you · just now/u),
    ).toBeVisible();
    await expect(
      await sheet.findByText("Wait until database migration finishes."),
    ).toBeVisible();
  },
};

export const ApprovalConflictRefusal: Story = {
  name: "Approval · already declined conflict",
  render: () => (
    <DecisionHarness mode="deploy-approval" failureScenario="conflict" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Approve" }));
    await expect(
      await page.findByText(/already declined by Miles Carter/u),
    ).toBeVisible();
  },
};

export const ApprovalConflictRefusalPhone: Story = {
  name: "Approval · already declined conflict on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness mode="deploy-approval" phone failureScenario="conflict" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Approve" }));
    await expect(
      await page.findByText(/already declined by Miles Carter/u),
    ).toBeVisible();
  },
};

export const QuestionWithdrawnRefusal: Story = {
  name: "Waiting · withdrawn request refusal",
  render: () => <DecisionHarness mode="question" failureScenario="withdrawn" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(await page.findByText(/withdrawn by Harbor/u)).toBeVisible();
  },
};

export const QuestionWithdrawnRefusalPhone: Story = {
  name: "Waiting · withdrawn request refusal on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness mode="question" phone failureScenario="withdrawn" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(await page.findByText(/withdrawn by Harbor/u)).toBeVisible();
  },
};

export const QuestionPermissionLoss: Story = {
  name: "Waiting · permission loss drops to view-only",
  render: () => (
    <DecisionHarness mode="question" failureScenario="permission" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(
      await page.findByText(
        "Only contributors in this space can answer requests.",
      ),
    ).toBeVisible();
    await expect(
      await page.findByRole("region", { name: "Waiting on you · Read-only" }),
    ).toBeVisible();
  },
};

export const QuestionPermissionLossPhone: Story = {
  name: "Waiting · permission loss on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness mode="question" phone failureScenario="permission" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(
      await page.findByText(
        "Only contributors in this space can answer requests.",
      ),
    ).toBeVisible();
  },
};

export const QuestionBeatenPick: Story = {
  name: "Waiting · pick beaten by chat answer",
  render: () => <DecisionHarness mode="question" failureScenario="beaten" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(
      await page.findByText("Already answered by you in chat at 10:24 AM."),
    ).toBeVisible();
    await expect(await page.findByText(/has your answer/u)).toBeVisible();
  },
};

export const QuestionBeatenPickPhone: Story = {
  name: "Waiting · pick beaten by chat answer on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <DecisionHarness mode="question" phone failureScenario="beaten" />
  ),
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^Dec 12/u }),
    );
    await expect(
      await page.findByText("Already answered by you in chat at 10:24 AM."),
    ).toBeVisible();
    await expect(await page.findByText(/has your answer/u)).toBeVisible();
  },
};

export const ApprovalReadOnly: Story = {
  name: "Approval · read-only when waiting on someone else",
  render: () => <DecisionHarness mode="deploy-approval" readOnly />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByText("Waiting on \u2068Miles\u2069"),
    ).toBeVisible();
    await expect(await page.findByText("orders-worker")).toBeVisible();
    await expect(
      page.queryByRole("button", { name: "Approve" }),
    ).not.toBeInTheDocument();
  },
};

export const ApprovalReadOnlyPhone: Story = {
  name: "Approval · read-only when waiting on someone else on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <DecisionHarness mode="deploy-approval" readOnly phone />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("button", { name: "See details" }),
    ).toBeVisible();
  },
};

export const ReviewAsViewer: Story = {
  name: "Review as a Viewer",
  args: { state: "served-viewer" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await waitFor(async () => {
      await expect(view.getByText("Miles Carter checked this")).toBeVisible();
      await expect(view.getByText(/says it passes/u)).toBeVisible();
      await expect(view.getByText("not run")).toBeVisible();
      await expect(
        view.getByText("failure reported by Priya Nair"),
      ).toBeVisible();
    });
    await userEvent.click(
      view.getByRole("button", {
        name: /Sidebar navigation order matches help center index/u,
      }),
    );
    await waitFor(async () => {
      await expect(view.getByText("Miles Carter")).toBeVisible();
      await expect(
        view.getByText(/Confirmed against routes\.json on staging/u),
      ).toBeVisible();
    });
    await userEvent.click(
      view.getByRole("button", {
        name: /Long verification report resolves for all onboarding pages/u,
      }),
    );
    await waitFor(async () => {
      await expect(
        view.getByRole("link", {
          name: /long-verification-run-report-output\.html/u,
        }),
      ).toBeVisible();
    });
    await userEvent.click(
      view.getByRole("button", {
        name: /Support hours banner matches weekday schedule/u,
      }),
    );
    await waitFor(async () => {
      await expect(view.getByText("Priya Nair")).toBeVisible();
    });
    await expect(
      view.queryByRole("button", { name: "Check this" }),
    ).not.toBeInTheDocument();
    await expect(
      view.queryByRole("button", {
        name: /^(Accept|Looks good|Ask for changes|Request changes|Decline)/u,
      }),
    ).not.toBeInTheDocument();
  },
};

export const ReviewAsViewerPhone: Story = {
  name: "Review as a Viewer on a phone",
  args: { state: "served-viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: ReviewAsViewer.play,
};

export const NothingTested: Story = {
  name: "Nothing tested, no review",
  args: { state: "served-empty-tested" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    await expect(
      await view.findByRole("button", { name: "Looks good" }),
    ).toBeVisible();
    await expect(
      view.queryByText(/Tested|None stated/u),
    ).not.toBeInTheDocument();
  },
};

export const NothingTestedPhone: Story = {
  ...NothingTested,
  name: "Nothing tested, no review on a phone",
  args: { state: "served-empty-tested", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CompareAttempts: Story = {
  name: "Compare attempts",
  args: { state: "served-compare" },
};

export const CompareAttemptsPhone: Story = {
  name: "Compare attempts on a phone",
  args: { state: "served-compare", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewAttemptInProgress: Story = {
  name: "A new attempt in progress",
  args: { state: "served-rework" },
};

export const NewAttemptInProgressPhone: Story = {
  name: "A new attempt in progress on a phone",
  args: { state: "served-rework", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

async function submitFailedCheck({
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const view = within(canvasElement);
  await userEvent.click(await view.findByRole("button", { name: "Fail" }));
  const note = await view.findByRole("textbox");
  await userEvent.type(note, "Staging link returned 404 after redirect.");
  const submit = view.getByRole("button", { name: "Record failure" });
  await userEvent.click(submit);
  const error = await view.findByText("Couldn’t save check. Try again.");
  await expect(error).toBeVisible();
  await expect(note).toHaveValue("Staging link returned 404 after redirect.");
  return { view, submit };
}

export const CheckCouldNotBeSaved: Story = {
  name: "Check could not be saved",
  args: { state: "served-check-error" },
  async play(context) {
    const { view } = await submitFailedCheck(context);
    await expect(view.getByText("To review")).toBeVisible();
    await expect(view.getByText(/Waiting on you/u)).toBeVisible();
    await expect(view.queryByText(/Waiting on Elena/u)).not.toBeInTheDocument();
    await expect(
      view.queryByRole("button", { name: /^Looks good$|^Accept version/u }),
    ).not.toBeInTheDocument();
  },
};

export const CheckCouldNotBeSavedPhone: Story = {
  name: "Check could not be saved on a phone",
  args: { state: "served-check-error", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play(context) {
    const view = within(context.canvasElement);
    const checks = view.getByRole("button", { name: "1 of 2 checked" });
    if (checks.getAttribute("aria-expanded") !== "true") {
      await context.userEvent.click(checks);
    }
    const { view: checkView } = await submitFailedCheck(context);
    await expect(
      checkView.queryByRole("button", {
        name: /^Looks good$|^Accept version/u,
      }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      await checkView.findByRole("button", { name: "See details" }),
    );
    const dialog = within(
      await within(context.canvasElement.ownerDocument.body).findByRole(
        "dialog",
      ),
    );
    await expect(dialog.getByText("To review")).toBeVisible();
  },
};

export const CheckSavedAfterRetry: Story = {
  name: "Check could not be saved · saved on retry",
  args: { state: "served-check-error" },
  async play(context) {
    const { view, submit } = await submitFailedCheck(context);
    await context.userEvent.click(submit);
    await waitFor(async () => {
      await expect(
        view.getByText("failure reported by Elena Ortiz"),
      ).toBeVisible();
      await expect(
        view.getByText(/Staging link returned 404 after redirect\./u),
      ).toBeVisible();
    });
  },
};

export const CheckSavedAfterRetryPhone: Story = {
  ...CheckSavedAfterRetry,
  name: "Check could not be saved · saved on retry on a phone",
  args: { state: "served-check-error", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeclineDuplicate: Story = {
  name: "Decline a duplicate",
  args: { state: "served-decline-duplicate" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await view.findByRole("button", { name: "Decline" }));
    const reviewDialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await reviewDialog.findByRole("button", { name: "Duplicate of…" }),
    );
    const keyInput = await reviewDialog.findByRole("textbox", {
      name: "Duplicate task key",
    });
    await userEvent.type(keyInput, "T-999");
    await userEvent.click(
      reviewDialog.getByRole("button", { name: "Decline" }),
    );
    await expect(
      await reviewDialog.findByText("T-999 isn’t a task in this space."),
    ).toBeVisible();
    await expect(
      canvasElement.querySelector("[data-result-review-sheet]"),
    ).not.toHaveTextContent("T-999 isn’t a task in this space.");
    await expect(keyInput).toHaveValue("T-999");
    await userEvent.clear(keyInput);
    await userEvent.type(keyInput, "T-71");
    await expect(
      reviewDialog.getByRole("button", { name: "Decline" }),
    ).toBeEnabled();
    await userEvent.click(
      reviewDialog.getByRole("button", { name: "Decline" }),
    );
    await expect(
      await view.findByText("Declined", { exact: true }),
    ).toBeVisible();
    const details = await openFoldSection(canvasElement, /^Details$/u);
    await expect(details.getByText(/duplicate of T-71/iu)).toBeVisible();
  },
};

export const DeclineDuplicatePhone: Story = {
  name: "Decline a duplicate on a phone",
  args: { state: "served-decline-duplicate", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await view.findByRole("button", { name: "Decline" }));
    const reviewDialog = within(await page.findByRole("dialog"));
    await userEvent.click(
      await reviewDialog.findByRole("button", { name: "Duplicate of…" }),
    );
    const keyInput = await reviewDialog.findByRole("textbox", {
      name: "Duplicate task key",
    });
    await userEvent.type(keyInput, "T-999");
    await userEvent.click(
      reviewDialog.getByRole("button", { name: "Decline" }),
    );
    await expect(
      await reviewDialog.findByText("T-999 isn’t a task in this space."),
    ).toBeVisible();
    await expect(keyInput).toHaveValue("T-999");
  },
};

export const SomeoneElseDecided: Story = {
  name: "Someone else decided",
  args: { state: "served-already-decided" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const accept = await view.findByRole("button", { name: "Looks good" });
    await new Promise((resolve) => {
      setTimeout(resolve, 650);
    });
    await userEvent.click(accept);
    await waitFor(async () => {
      await expect(view.getByText("Nothing new was recorded.")).toBeVisible();
      await expect(view.getByText("Returned")).toBeVisible();
    });
  },
};

export const SomeoneElseDecidedPhone: Story = {
  name: "Someone else decided on a phone",
  args: { state: "served-already-decided", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    const accept = await view.findByRole("button", { name: "Looks good" });
    await new Promise((resolve) => {
      setTimeout(resolve, 650);
    });
    await userEvent.click(accept);
    await waitFor(async () => {
      await expect(view.getByText("Nothing new was recorded.")).toBeVisible();
    });
    await userEvent.click(
      await page.findByRole("button", { name: /^More for /u }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Details" }),
    );
    const details = within(await page.findByRole("dialog"));
    await expect(details.getByText("Returned")).toBeVisible();
  },
};

export const NewerResultArrivedSwitch: Story = {
  name: "A newer result arrived · switches to version 2",
  args: { state: "served-version-changed" },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const accept = await view.findByRole("button", { name: "Looks good" });
    await new Promise((resolve) => {
      setTimeout(resolve, 650);
    });
    await userEvent.click(accept);
    await expect(
      await view.findByText(
        "Nothing was recorded. T-78’s result is at v2; the answer was for v1.",
      ),
    ).toBeVisible();
    await userEvent.click(
      await view.findByRole("button", { name: "View latest version" }),
    );
    await waitFor(async () => {
      await expect(
        view.getByRole("button", { name: "Looks good" }),
      ).toBeVisible();
    });
  },
};

export const NewerResultArrivedPhone: Story = {
  name: "A newer result arrived on a phone",
  args: { state: "served-version-changed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const accept = await view.findByRole("button", { name: "Looks good" });
    await new Promise((resolve) => {
      setTimeout(resolve, 650);
    });
    await userEvent.click(accept);
    await expect(
      await view.findByText(
        "Nothing was recorded. T-78’s result is at v2; the answer was for v1.",
      ),
    ).toBeVisible();
  },
};

export const OwnAgentContributor: Story = {
  name: "Own agent result · Contributor",
  args: { state: "served-own-party-contributor" },
  async play({ canvasElement }) {
    const view = within(canvasElement);
    await waitFor(async () => {
      await expect(
        view.getByText(/An owner or admin of Crew launch may accept it\./u),
      ).toBeVisible();
    });
    await expect(
      view.queryByRole("button", { name: "Looks good" }),
    ).not.toBeInTheDocument();
    await expect(
      view.getByRole("button", { name: "Ask for changes" }),
    ).toBeEnabled();
    await expect(view.getByRole("button", { name: "Decline" })).toBeEnabled();
  },
};

function baseTaskProps(
  working: ReturnType<typeof taskSample>,
  tab: TaskPageViewProps["tab"],
  onTabChange: (tab: TaskPageViewProps["tab"]) => void,
) {
  return {
    ...working,
    navigation: sampleNavigation(sharedFrame, undefined, true),
    webBase: "https://lorebay.example.com",
    namespace: world.org.slug,
    spaceId: working.scene.spaceId,
    spaceSlug: working.scene.space,
    taskId: working.scene.id,
    taskKey: working.scene.key,
    earlierVerdicts: [],
    reviewers: [],
    latestVersion: working.version,
    tab,
    onTabChange,
    previewFile: null,
    onPreviewFileChange: noop,
    onResultFileChange: noop,
    onVersionChange: noop,
    onChapterChange: noop,
    decisionOpen: false,
    onDecisionOpenChange: noop,
    dialog: null,
    onDialogChange: noop,
    onStepUpChange: noop,
    navigate: noop,
    onRetry: noop,
    onLatest: noop,
    onVerdict: () => false,
    onReview: noop,
    onTest: noop,
    onCancel: noop,
    onAnswer: async () => {
      await Promise.resolve();
      return { ok: true as const };
    },
    onUndoAnswer: async () => {
      await Promise.resolve();
      return { ok: true as const };
    },
  };
}

function NonBlockingQuestionStory({ phone = false }: { phone?: boolean }) {
  const working = taskSample("working", phone, false, false, []);
  const waiting = taskSample("waiting", phone, false, false, []);
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>(working.tab);
  const ask = waiting.scene.ask
    ? {
        ...waiting.scene.ask,
        id: "R-31",
        requestKey: "R-31",
        blocking: false,
        forReader: true,
        canDecide: true,
      }
    : undefined;
  return (
    <StoryAppFrame spaceId={working.scene.spaceId} title={working.scene.title}>
      <TaskPageView
        {...baseTaskProps(working, tab, setTab)}
        scene={{
          ...working.scene,
          ask,
          facts: [
            ...working.scene.facts,
            {
              id: "wait-open-q",
              label: "Open question",
              value: "you",
              sub: "R-32 · Doesn’t block task · Asked 25 min ago",
              keepSub: true,
            },
          ],
        }}
      />
    </StoryAppFrame>
  );
}

export const NonBlockingQuestion: Story = {
  name: "Working task with open non-blocking question",
  render: () => <NonBlockingQuestionStory />,
};

export const NonBlockingQuestionPhone: Story = {
  name: "Working task with open non-blocking question · phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <NonBlockingQuestionStory phone />,
};

function GoalPickerStory({ phone = false }: { phone?: boolean }) {
  const working = taskSample("working", phone, false, false, []);
  const options = world.goals.slice(0, 3).map((goal) => ({
    id: goal.id,
    key: goal.key,
    title: goal.name,
  }));
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("details");
  const [current, setCurrent] = useState<(typeof options)[number] | null>(null);
  const scene: Scene = current
    ? {
        ...working.scene,
        facts: [
          ...working.scene.facts.filter((fact) => fact.id !== "goal"),
          {
            id: "goal",
            label: "Goal",
            value: `${current.key} · ${current.title}`,
          },
        ],
      }
    : {
        ...working.scene,
        facts: working.scene.facts.filter((fact) => fact.id !== "goal"),
      };
  return (
    <StoryAppFrame spaceId={working.scene.spaceId} title={working.scene.title}>
      <TaskPageView
        {...baseTaskProps(working, tab, setTab)}
        scene={scene}
        filing={{
          current,
          options,
          pending: false,
          onSelect: (next) => {
            setCurrent(
              next === "unfiled"
                ? null
                : (options.find((option) => option.id === next) ?? null),
            );
          },
        }}
      />
    </StoryAppFrame>
  );
}

export const GoalPicker: Story = {
  name: "Task page, working, goal picker",
  render: () => <GoalPickerStory />,
};

export const GoalPickerPhone: Story = {
  name: "Task page, working, goal picker on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <GoalPickerStory phone />,
};

function ReviewFormsLoseAccessStory({
  phone = false,
  loseAccess,
}: {
  phone?: boolean;
  loseAccess?: Ref<() => void>;
}) {
  const sample = taskSample("review-sheet", phone, false, false, []);
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [dialog, setDialog] = useState<TaskPageViewProps["dialog"]>("accepted");
  const [lost, setLost] = useState(false);
  useImperativeHandle(
    loseAccess,
    () => () => {
      setLost(true);
    },
    [],
  );
  const base = baseTaskProps(sample, tab, setTab);
  const permissions = new Set(base.navigation.permissions);
  if (lost) permissions.delete("write_content");
  return (
    <StoryAppFrame spaceId={sample.scene.spaceId} title={sample.scene.title}>
      <TaskPageView
        {...base}
        navigation={{ ...base.navigation, permissions }}
        canAct={!lost}
        canAccept={!lost}
        canDecideResult={!lost}
        liveResult={{
          spaceId: sample.scene.spaceId,
          taskId: sample.scene.id,
          version: sample.version,
          reviewRevision: 0,
        }}
        dialog={dialog}
        onDialogChange={setDialog}
        onTest={lost ? undefined : () => ({ ok: true as const })}
        onVerdict={() => true}
      />
    </StoryAppFrame>
  );
}

function playReviewFormsLoseAccess(phone: boolean): NonNullable<Story["play"]> {
  return async ({ mount, canvasElement }) => {
    const loseAccess = createRef<() => void>();
    await mount(
      <ReviewFormsLoseAccessStory phone={phone} loseAccess={loseAccess} />,
    );
    const page = within(canvasElement.ownerDocument.body);
    const sheet = within(
      await page.findByRole("dialog", { name: /^Review version /u }),
    );
    await userEvent.click(
      sheet.getByRole("radio", { name: "Ask for changes" }),
    );
    const changeBox = await sheet.findByRole("textbox", {
      name: "What should change?",
    });
    await userEvent.type(changeBox, "Clarify the rollout check.");
    if (!phone)
      await userEvent.click(sheet.getByRole("button", { name: /^Tested/u }));
    await userEvent.click(
      await sheet.findByRole("button", { name: /Reads clearly/u }),
    );
    await userEvent.click(
      await sheet.findByRole("button", { name: "Check this" }),
    );
    await userEvent.click(await sheet.findByRole("button", { name: "Fail" }));
    const checkBox = await sheet.findByRole("textbox", {
      name: "What did you see?",
    });
    await userEvent.type(checkBox, "Too much jargon.");
    loseAccess.current?.();
    await waitFor(async () => {
      await expect(
        sheet.getByRole("button", { name: "Ask for changes" }),
      ).toBeDisabled();
      await expect(
        sheet.getByRole("button", { name: "Record failure" }),
      ).toBeDisabled();
    });
    await expect(changeBox).toHaveValue("Clarify the rollout check.");
    await expect(changeBox).toHaveAttribute("readonly");
    await expect(checkBox).toHaveValue("Too much jargon.");
    await expect(checkBox).toHaveAttribute("readonly");
    await expect(
      sheet.getAllByText("This space is read-only.").length,
    ).toBeGreaterThanOrEqual(2);
  };
}

export const ReviewFormsKeepWordsOnAccessLoss: Story = {
  name: "Review sheet · keeps typed words when access is lost",
  play: playReviewFormsLoseAccess(false),
};

export const ReviewFormsKeepWordsOnAccessLossPhone: Story = {
  name: "Phone · review sheet keeps typed words when access is lost",
  globals: { viewport: { value: "phone", isRotated: false } },
  play: playReviewFormsLoseAccess(true),
};

const storyPerson = (index: number) =>
  world.people[index] ?? { id: world.me.personal, name: world.me.name };
const sampleViewer = storyPerson(0);
const sampleReviewerC = storyPerson(1);
const sampleReviewerA = storyPerson(2);
const sampleReviewerB = storyPerson(3);

const twelveValues = Array.from(
  { length: 12 },
  (_, index) => `tx_000984${String(219 + index)}`,
).join(", ");
const fortyEightValues = Array.from(
  { length: 48 },
  (_, index) => `tx_000984${String(219 + index)}`,
).join(", ");

const firstTwoCheck = {
  id: "V-1",
  title: "All expected refund rows are present",
  state: "claimed" as const,
  claimedOutcome: "pass" as const,
  claimedBy: "Builder",
  who: "Builder",
  whoKind: "agent" as const,
  harness: "claude-code",
  when: "December 31",
  evidence: twelveValues,
  outcomes: [
    {
      id: "o-1",
      pass: true,
      by: {
        kind: "agent" as const,
        id: "agent-builder",
        name: "Builder",
        harness: "claude-code",
      },
      at: "December 31",
      evidence: twelveValues,
      independent: false,
    },
  ],
};

const secondTwoCheck = {
  id: "V-2",
  title: "The export opens in the reporting dashboard",
  state: "unchecked" as const,
  claimedOutcome: "not_run" as const,
  outcomes: [],
};

const twoChecksSample = [firstTwoCheck, secondTwoCheck];

const manyChecksSample = [
  {
    id: "V-1",
    title: "All expected refund rows are present",
    state: "passed" as const,
    who: sampleReviewerA.name,
    whoId: sampleReviewerA.id,
    whoKind: "person" as const,
    when: "December 31",
    outcomes: [
      {
        id: "o-p1",
        pass: true,
        by: {
          kind: "person" as const,
          id: sampleReviewerA.id,
          name: sampleReviewerA.name,
        },
        at: "December 31",
        independent: true,
      },
    ],
  },
  {
    id: "V-2",
    title: "The export opens in the reporting dashboard",
    state: "passed" as const,
    who: sampleReviewerB.name,
    whoId: sampleReviewerB.id,
    whoKind: "person" as const,
    when: "December 31",
    outcomes: [
      {
        id: "o-p2",
        pass: true,
        by: {
          kind: "person" as const,
          id: sampleReviewerB.id,
          name: sampleReviewerB.name,
        },
        at: "December 31",
        independent: true,
      },
    ],
  },
  {
    id: "V-3",
    title: "Refund dates are in the time zone of the shop, not of the server",
    state: "passed" as const,
    who: sampleReviewerC.name,
    whoId: sampleReviewerC.id,
    whoKind: "person" as const,
    when: "December 31",
    outcomes: [
      {
        id: "o-p3",
        pass: true,
        by: {
          kind: "person" as const,
          id: sampleReviewerC.id,
          name: sampleReviewerC.name,
        },
        at: "December 31",
        independent: true,
      },
    ],
  },
  {
    id: "V-4",
    title: "Customer names and card numbers are left out of the exported file",
    state: "passed" as const,
    who: sampleReviewerB.name,
    whoId: sampleReviewerB.id,
    whoKind: "person" as const,
    when: "December 31",
    outcomes: [],
  },
  {
    id: "V-5",
    title:
      "Every currency subtotal reconciles to the penny with the ledger export",
    state: "passed" as const,
    who: sampleReviewerA.name,
    whoId: sampleReviewerA.id,
    whoKind: "person" as const,
    when: "December 31",
    outcomes: [],
  },
  {
    id: "V-6",
    title: "Every refund over $500 has the name of the person who approved it",
    state: "failed" as const,
    who: sampleReviewerA.name,
    whoId: sampleReviewerA.id,
    whoKind: "person" as const,
    when: "Today",
    evidence:
      "Read all 96 refunds over $500. The column Approved by is filled in refunds-december.csv",
    claimedOutcome: "pass" as const,
    claimedBy: "Builder",
    outcomes: [
      {
        id: "o-claim",
        pass: true,
        by: {
          kind: "agent" as const,
          id: "agent-builder",
          name: "Builder",
          harness: "claude-code",
        },
        at: "December 31",
        evidence:
          "Read all 96 refunds over $500. The column Approved by is filled in refunds-december.csv",
        independent: false,
      },
      {
        id: "o-fail-old",
        pass: false,
        by: {
          kind: "person" as const,
          id: sampleReviewerB.id,
          name: sampleReviewerB.name,
        },
        at: "December 31",
        note: "Missing approval note on tx_000984221.",
        independent: true,
      },
      {
        id: "o-fail-new",
        pass: false,
        by: {
          kind: "person" as const,
          id: sampleReviewerA.id,
          name: sampleReviewerA.name,
        },
        at: "Today",
        note: "Two refunds have no name: tx_000984227 and tx_000984303.",
        independent: true,
      },
    ],
  },
  {
    id: "V-7",
    title:
      "Refunds in euros and pounds use the exchange rate of the day they were paid out",
    state: "claimed" as const,
    claimedOutcome: "pass" as const,
    claimedBy: "Builder",
    who: "Builder",
    whoKind: "agent" as const,
    when: "December 31",
    outcomes: [],
  },
  {
    id: "V-8",
    title:
      "The totals for each payment provider match the December bank statement",
    state: "unchecked" as const,
    claimedOutcome: "not_run" as const,
    outcomes: [],
  },
  {
    id: "V-9",
    title: "No refund appears twice, also when it was paid out in two parts",
    state: "unchecked" as const,
    claimedOutcome: "not_run" as const,
    outcomes: [],
  },
];

function WordsResultStory({
  phone = false,
  headline = "Reconciled the December refund export.",
  title = "Verify the December refund export",
  checks = twoChecksSample,
  noReviewerReason = "No one else can review here yet.",
  initialCheck,
  decisionError,
  pendingVerdict = false,
  verdictConflict,
  canRequestReview = false,
  reviewers = [],
  activityCount = 4,
  commentScenario = "populated",
  onRecord,
}: {
  phone?: boolean;
  headline?: string;
  title?: string;
  checks?: TaskPageViewProps["tested"];
  noReviewerReason?: string;
  initialCheck?: string;
  decisionError?: string;
  pendingVerdict?: boolean;
  verdictConflict?: TaskPageViewProps["verdictConflict"];
  canRequestReview?: boolean;
  reviewers?: readonly string[];
  activityCount?: number;
  commentScenario?: "empty" | "populated";
  onRecord?: (
    id: string,
    result: "passed" | "failed",
    words: string,
  ) => { ok: boolean; error?: string; latest?: boolean } | undefined;
}) {
  const sample = taskSample(
    "served-decline-duplicate",
    phone,
    false,
    false,
    [],
  );
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [items, setItems] = useState(checks);
  const base = baseTaskProps(sample, tab, setTab);
  const resultComments = useCommentsStory("result", commentScenario, 1, 1, {
    id: base.scene.id,
    label: title,
    named: title,
  });
  const historyChapters =
    base.content.history && base.content.history.length > 0
      ? base.content.history
      : taskSample("review", phone, false, false, []).content.history;
  const released = new Set(base.navigation.released);
  released.add("comments");
  const verdictAsk = {
    id: "R-1",
    taskId: base.scene.id,
    spaceId: base.scene.spaceId,
    kind: "verdict" as const,
    who: "Builder",
    harness: "claude-code",
    verb: "asks",
    title: headline,
    short: headline,
    act: "Review",
    forReader: true,
    canDecide: true,
  };
  return (
    <StoryAppFrame
      spaceId={sample.scene.spaceId}
      title={title}
      hideDesktopHeader
    >
      <TaskPageView
        {...base}
        navigation={{ ...base.navigation, released }}
        resultComments={{
          ...resultComments.record,
          recordId: base.scene.id,
        }}
        layout="page"
        device={phone ? "phone" : "desktop"}
        viewerId={sampleViewer.id}
        documents={[]}
        files={[]}
        failedDocuments={[]}
        content={{
          delivered: {},
          history: historyChapters,
        }}
        historyPage={{
          total: activityCount,
          hasMore: false,
          loading: false,
          onMore: noop,
        }}
        initialCheck={initialCheck}
        decisionError={decisionError}
        pendingVerdict={pendingVerdict}
        verdictConflict={verdictConflict}
        canAccept
        canAnswer
        canAct
        canDecideResult
        canRequestReview={canRequestReview}
        reviewers={reviewers}
        scene={{
          ...base.scene,
          kind: "delivered",
          status: "to review",
          title,
          headline,
          agent: "Builder",
          harness: "claude-code",
          noReviewerReason: noReviewerReason || undefined,
          word: "Done",
          tone: "ok",
          ask: verdictAsk,
        }}
        tested={items}
        onTest={(id, result, words) => {
          const outcome = onRecord?.(id, result, words);
          if (outcome && !outcome.ok) return outcome;
          setItems((current) =>
            current.map((entry) =>
              entry.id !== id
                ? entry
                : {
                    ...entry,
                    state: result,
                    who: sampleViewer.name,
                    whoId: sampleViewer.id,
                    whoKind: "person" as const,
                    when: "Today",
                    outcomes: [
                      ...(entry.outcomes ?? []),
                      {
                        id: `saved-${id}-${String(Date.now())}`,
                        pass: result === "passed",
                        by: {
                          kind: "person" as const,
                          id: sampleViewer.id,
                          name: sampleViewer.name,
                        },
                        at: "Today",
                        note: words || undefined,
                        independent: true,
                      },
                    ],
                  },
            ),
          );
          return { ok: true as const };
        }}
      />
    </StoryAppFrame>
  );
}

export const ResultReviewWords: Story = {
  name: "Words result · two checks",
  tags: ["rtl"],
  render: () => <WordsResultStory />,
};

export const ResultReviewWordsPhone: Story = {
  name: "Phone · words result, two checks",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone />,
};

export const ResultReviewWordsNoChecks: Story = {
  name: "Words result · no checks agreed",
  render: () => <WordsResultStory checks={[]} />,
};

export const ResultReviewWordsOneSentence: Story = {
  name: "Words result · one sentence",
  render: () => (
    <WordsResultStory
      headline="Updated the Q4 invoice totals to match the signed contract."
      checks={[]}
    />
  ),
};

export const ResultReviewWordsNoChecksPhone: Story = {
  name: "Phone · words result, no checks agreed",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone checks={[]} />,
};

export const ResultReviewWordsMany: Story = {
  name: "Words result · nine checks, one failed",
  tags: ["rtl"],
  render: () => (
    <WordsResultStory
      title="Reconcile the December refunds with the bank"
      headline="1,284 refunds match the bank. Three were paid twice and are marked in the export."
      checks={manyChecksSample}
      noReviewerReason=""
      activityCount={31}
      canRequestReview
      reviewers={[
        sampleReviewerA.name,
        sampleReviewerB.name,
        sampleReviewerC.name,
      ]}
    />
  ),
  async play({ canvasElement }) {
    const view = within(canvasElement);
    const rows = canvasElement.querySelectorAll("[data-check-row]");
    await expect(rows.length).toBe(4);
    await expect(rows[0]).toHaveTextContent(/Failed, says.*Priya Nair/u);
    await expect(
      await view.findByRole("button", {
        name: /Show 5 that passed/u,
      }),
    ).toBeVisible();
  },
};

export const ResultReviewWordsManyOpen: Story = {
  name: "Words result · nine checks, passed rows shown",
  render: () => (
    <WordsResultStory
      title="Reconcile the December refunds with the bank"
      headline="1,284 refunds match the bank. Three were paid twice and are marked in the export."
      checks={manyChecksSample}
      noReviewerReason=""
      activityCount={31}
      canRequestReview
      reviewers={[
        sampleReviewerA.name,
        sampleReviewerB.name,
        sampleReviewerC.name,
      ]}
    />
  ),
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const toggle = await view.findByRole("button", {
      name: /Show 5 that passed/u,
    });
    await userEvent.click(toggle);
    await expect(
      canvasElement.querySelectorAll("[data-check-row]").length,
    ).toBe(9);
    await expect(
      view.queryByRole("button", { name: /Show 5 that passed/u }),
    ).toBeNull();
  },
};

export const ResultReviewWordsManyPhone: Story = {
  name: "Phone · words result, nine checks",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      title="Reconcile the December refunds with the bank"
      headline="1,284 refunds match the bank. Three were paid twice and are marked in the export."
      checks={manyChecksSample}
      noReviewerReason=""
    />
  ),
};

export const ResultReviewWordsManyOpenPhone: Story = {
  name: "Phone · words result, nine checks, passed rows shown",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      title="Reconcile the December refunds with the bank"
      headline="1,284 refunds match the bank. Three were paid twice and are marked in the export."
      checks={manyChecksSample}
      noReviewerReason=""
    />
  ),
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const toggle = await view.findByRole("button", {
      name: /Show 5 that passed/u,
    });
    await userEvent.click(toggle);
    await expect(
      canvasElement.querySelectorAll("[data-check-row]").length,
    ).toBe(9);
    await expect(
      view.queryByRole("button", { name: /Show 5 that passed/u }),
    ).toBeNull();
  },
};

export const ResultReviewWordsDecided: Story = {
  name: "Words result · every check passed by you",
  render: () => (
    <WordsResultStory
      checks={twoChecksSample.map((item) => ({
        ...item,
        state: "passed" as const,
        who: sampleViewer.name,
        whoId: sampleViewer.id,
        whoKind: "person" as const,
        when: "Today",
      }))}
    />
  ),
};

export const ResultReviewWordsDecidedPhone: Story = {
  name: "Phone · every check passed by you",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      checks={twoChecksSample.map((item) => ({
        ...item,
        state: "passed" as const,
        who: sampleViewer.name,
        whoId: sampleViewer.id,
        whoKind: "person" as const,
        when: "Today",
      }))}
    />
  ),
};

export const ResultReviewCheckGrid: Story = {
  name: "Words result · opened check, 12 values",
  tags: ["rtl"],
  render: () => <WordsResultStory initialCheck="V-1" />,
};

export const ResultReviewCheckGridPhone: Story = {
  name: "Phone · opened check, 12 values",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone initialCheck="V-1" />,
};

export const ResultReviewCheckAll48: Story = {
  name: "Words result · opened check, 48 values",
  render: () => (
    <WordsResultStory
      initialCheck="V-1"
      checks={[
        {
          ...firstTwoCheck,
          evidence: fortyEightValues,
          outcomes: [
            {
              id: "o-48",
              pass: true,
              by: {
                kind: "agent" as const,
                id: "agent-builder",
                name: "Builder",
                harness: "claude-code",
              },
              at: "December 31",
              evidence: fortyEightValues,
              independent: false,
            },
          ],
        },
        secondTwoCheck,
      ]}
    />
  ),
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const showAll = await view.findByRole("button", { name: /Show all 48/u });
    await userEvent.click(showAll);
    await expect(
      await view.findByRole("button", { name: /Show fewer/u }),
    ).toBeVisible();
  },
};

export const ResultReviewCheckAll48Phone: Story = {
  name: "Phone · opened check, 48 values",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      initialCheck="V-1"
      checks={[
        {
          ...firstTwoCheck,
          evidence: fortyEightValues,
          outcomes: [
            {
              id: "o-48",
              pass: true,
              by: {
                kind: "agent" as const,
                id: "agent-builder",
                name: "Builder",
                harness: "claude-code",
              },
              at: "December 31",
              evidence: fortyEightValues,
              independent: false,
            },
          ],
        },
        secondTwoCheck,
      ]}
    />
  ),
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const showAll = await view.findByRole("button", { name: /Show all 48/u });
    await userEvent.click(showAll);
    await expect(
      await view.findByRole("button", { name: /Show fewer/u }),
    ).toBeVisible();
  },
};

export const ResultReviewCheckUnchecked: Story = {
  name: "Words result · opened check, nobody checked yet",
  render: () => <WordsResultStory initialCheck="V-2" />,
};

export const ResultReviewCheckUncheckedPhone: Story = {
  name: "Phone · opened check, nobody checked yet",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone initialCheck="V-2" />,
};

export const ResultReviewCheckPassForm: Story = {
  name: "Words result · pass check form and draft persistence",
  render: () => <WordsResultStory initialCheck="V-1" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(await view.findByRole("button", { name: "Pass" }));
    const field = await view.findByRole("textbox", {
      name: "What did you see?",
    });
    await userEvent.type(field, "The checked refund rows match the ledger.");
    await userEvent.click(await view.findByRole("button", { name: "Back" }));
    await userEvent.click(
      await view.findByRole("button", { name: "Next check" }),
    );
    await userEvent.click(
      await view.findByRole("button", { name: "Previous check" }),
    );
    await expect(
      await view.findByRole("textbox", { name: "What did you see?" }),
    ).toHaveValue("The checked refund rows match the ledger.");
    await userEvent.click(
      await view.findByRole("button", { name: "Pass check" }),
    );
    await expect(
      await view.findByRole("heading", {
        name: "The export opens in the reporting dashboard",
      }),
    ).toBeVisible();
  },
};

export const ResultReviewCheckPassOpen: Story = {
  name: "Words result · pass check form open",
  render: () => <WordsResultStory initialCheck="V-1" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(await view.findByRole("button", { name: "Pass" }));
    const field = await view.findByRole("textbox", {
      name: "What did you see?",
    });
    await userEvent.type(
      field,
      "The checked refund rows match the December ledger.",
    );
  },
};

export const ResultReviewCheckPassOpenPhone: Story = {
  name: "Phone · pass check form open",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone initialCheck="V-1" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(await view.findByRole("button", { name: "Pass" }));
    const field = await view.findByRole("textbox", {
      name: "What did you see?",
    });
    await userEvent.type(
      field,
      "The checked refund rows match the December ledger.",
    );
  },
};

export const ResultReviewCheckFailForm: Story = {
  name: "Words result · fail check form",
  render: () => <WordsResultStory initialCheck="V-1" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(await view.findByRole("button", { name: "Fail" }));
    const field = await view.findByRole("textbox", { name: "What is wrong?" });
    await userEvent.type(field, "tx_000984227 is not in the December ledger.");
    await expect(
      view.getByRole("button", { name: "Fail check" }),
    ).toBeEnabled();
  },
};

export const ResultReviewCheckFailFormPhone: Story = {
  name: "Phone · fail check form",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone initialCheck="V-1" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    await userEvent.click(await view.findByRole("button", { name: "Fail" }));
    const field = await view.findByRole("textbox", { name: "What is wrong?" });
    await userEvent.type(field, "tx_000984227 is not in the December ledger.");
    await expect(
      view.getByRole("button", { name: "Fail check" }),
    ).toBeEnabled();
  },
};

export const ResultReviewCheckFailedHistory: Story = {
  name: "Words result · failed check history",
  render: () => (
    <WordsResultStory
      title="Reconcile the December refunds with the bank"
      checks={manyChecksSample}
      initialCheck="V-6"
      noReviewerReason=""
    />
  ),
};

export const ResultReviewCheckFailedHistoryPhone: Story = {
  name: "Phone · failed check history",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      title="Reconcile the December refunds with the bank"
      checks={manyChecksSample}
      initialCheck="V-6"
      noReviewerReason=""
    />
  ),
};

export const ResultReviewWordsError: Story = {
  name: "Words result · server refusal",
  render: () => (
    <WordsResultStory decisionError="The server refused this verdict. Try again." />
  ),
};

export const ResultReviewWordsErrorPhone: Story = {
  name: "Phone · server refusal",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      decisionError="The server refused this verdict. Try again."
    />
  ),
};

export const ResultReviewWordsPending: Story = {
  name: "Words result · saving verdict",
  render: () => <WordsResultStory pendingVerdict />,
};

export const ResultReviewWordsPendingPhone: Story = {
  name: "Phone · saving verdict",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone pendingVerdict />,
};

export const ResultReviewWordsChanged: Story = {
  name: "Words result · result changed while open",
  render: () => (
    <WordsResultStory
      verdictConflict={{
        kind: "version_changed",
        message: "A newer result arrived while this review was open.",
        fromVersion: 1,
      }}
    />
  ),
};

export const ResultReviewWordsChangedPhone: Story = {
  name: "Phone · result changed while open",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      verdictConflict={{
        kind: "version_changed",
        message: "A newer result arrived while this review was open.",
        fromVersion: 1,
      }}
    />
  ),
};

export const ResultReviewWordsLongNames: Story = {
  name: "Words result · long headline and 80-character check names",
  render: () => (
    <WordsResultStory
      title="Verify every regional settlement export before closing the quarterly audit ledger"
      headline="Reconciled every regional settlement export across North America, Europe, and Asia Pacific with three rounding discrepancies flagged for review."
      checks={[
        {
          ...firstTwoCheck,
          title:
            "Every cross-border refund above five hundred dollars carries the approver name",
        },
        {
          ...secondTwoCheck,
          title:
            "All duplicate payout splits across December bank statements reconcile cleanly",
        },
      ]}
    />
  ),
};

export const ResultReviewWordsComments: Story = {
  name: "Words result · comments panel open",
  render: () => <WordsResultStory commentScenario="populated" />,
  async play({ canvasElement, userEvent }) {
    const view = within(canvasElement);
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await view.findByRole("button", { name: /^Comments/u }),
    );
    await expect(
      await page.findByRole("heading", { name: "Comments" }),
    ).toBeVisible();
  },
};

export const ResultReviewWordsCommentsPhone: Story = {
  name: "Phone · words result, comments sheet open",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone commentScenario="populated" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^More for /u }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: /^Comments/u }),
    );
    await expect(
      await page.findByRole("heading", { name: "Comments" }),
    ).toBeVisible();
  },
};

export const ResultReviewWordsCommentsEmptyPhone: Story = {
  name: "Phone · words result, comments empty",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <WordsResultStory phone commentScenario="empty" />,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /^More for /u }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: /^Comments/u }),
    );
    await expect(
      await page.findByText(
        "Space members can start a conversation about this result.",
      ),
    ).toBeVisible();
  },
};

export const ResultReviewWordsLongNamesPhone: Story = {
  name: "Phone · long headline and 80-character check names",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <WordsResultStory
      phone
      title="Verify every regional settlement export before closing the quarterly audit ledger"
      headline="Reconciled every regional settlement export across North America, Europe, and Asia Pacific with three rounding discrepancies flagged for review."
      checks={[
        {
          ...firstTwoCheck,
          title:
            "Every cross-border refund above five hundred dollars carries the approver name",
        },
        {
          ...secondTwoCheck,
          title:
            "All duplicate payout splits across December bank statements reconcile cleanly",
        },
      ]}
    />
  ),
};

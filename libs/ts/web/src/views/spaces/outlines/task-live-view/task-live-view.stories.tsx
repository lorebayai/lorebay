import { sampleStoryWebBase } from "../../../../sample/sample-destination";
import { Button } from "@lorebay/ui/button";
import { useState } from "react";
import { world } from "@lorebay/ui/story-data";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { trackClipboardRefusal } from "../../../../sample/story-clipboard";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { taskLiveSample } from "../../../../sample/task-live";
import { TaskLiveStory } from "../../../../sample/task-live-story";
import type { TaskLiveScene } from "./model";

const meta = {
  title: "Spaces/Live views/Task live view",
  component: TaskLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TaskLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {
  name: "Task live view",
  args: { state: "working" },
};

export const DefaultPhone: Story = {
  name: "Task live view on a phone",
  args: { state: "working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Working: Story = {
  name: "Working · Help center page",
  args: { state: "working" },
};

export const WorkingPhone: Story = {
  name: "Working · Help center page on a phone",
  args: { state: "working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Waiting: Story = {
  name: "Waiting on you",
  args: { state: "waiting" },
};

export const WaitingPhone: Story = {
  name: "Task live view, waiting on you on a phone",
  args: { state: "waiting", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OpenQuestion: Story = {
  name: "Open question",
  args: { state: "open-question" },
};

export const OpenQuestionPhone: Story = {
  name: "Open question on a phone",
  args: { state: "open-question", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Other: Story = {
  name: "Waiting on someone else",
  args: { state: "other" },
};

export const OtherPhone: Story = {
  name: "Waiting on someone else on a phone",
  args: { state: "other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OtherNoChat: Story = {
  name: "Someone else · web only",
  args: { state: "other-no-chat" },
};

export const OtherNoChatPhone: Story = {
  name: "Someone else · web only on a phone",
  args: { state: "other-no-chat", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Two: Story = { name: "Two questions", args: { state: "two" } };

export const TwoPhone: Story = {
  name: "Two questions on a phone",
  args: { state: "two", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Held: Story = {
  name: "Answered with Undo",
  args: { state: "held" },
};

export const HeldPhone: Story = {
  name: "Answered with Undo on a phone",
  args: { state: "held", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Answered: Story = {
  name: "Answered",
  args: { state: "answered" },
};

export const AnsweredPhone: Story = {
  name: "Answered on a phone",
  args: { state: "answered", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AnswerRace: Story = {
  name: "Another answer won",
  args: { state: "answer-race" },
};

export const AnswerRacePhone: Story = {
  name: "Another answer won on a phone",
  args: { state: "answer-race", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Review: Story = {
  name: "Version 2 review open",
  args: { state: "review" },
};

export const ReviewPhone: Story = {
  name: "Version 2 review open on a phone",
  args: { state: "review", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Returned: Story = {
  name: "Returned attempt",
  args: { state: "returned" },
};

export const ReturnedPhone: Story = {
  name: "Returned attempt on a phone",
  args: { state: "returned", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Ended: Story = { name: "Ended", args: { state: "ended" } };

export const EndedPhone: Story = {
  name: "Ended on a phone",
  args: { state: "ended", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Failed: Story = { name: "Failed", args: { state: "failed" } };

export const FailedPhone: Story = {
  name: "Failed on a phone",
  args: { state: "failed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Canceled: Story = {
  name: "Canceled",
  args: { state: "canceled" },
};

export const CanceledPhone: Story = {
  name: "Canceled on a phone",
  args: { state: "canceled", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Children: Story = {
  name: "Children",
  args: { state: "children" },
};

export const ChildrenPhone: Story = {
  name: "Children on a phone",
  args: { state: "children", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Arrivals: Story = { name: "3 new", args: { state: "arrivals" } };

export const ArrivalsPhone: Story = {
  name: "3 new on a phone",
  args: { state: "arrivals", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Paused: Story = {
  name: "Hold updates",
  args: { state: "paused" },
};

export const PausedPhone: Story = {
  name: "Hold updates on a phone",
  args: { state: "paused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Resumed: Story = {
  name: "Updates resumed",
  args: { state: "resumed" },
};

export const ResumedPhone: Story = {
  name: "Updates resumed on a phone",
  args: { state: "resumed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone outline on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhonePhone: Story = {
  name: "Phone outline on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Overview: Story = {
  name: "Overview",
  args: { state: "overview" },
};

export const OverviewPhone: Story = {
  name: "Overview on a phone",
  args: { state: "overview", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Detail: Story = { name: "Detail", args: { state: "detail" } };

export const DetailPhone: Story = {
  name: "Detail on a phone",
  args: { state: "detail", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Older: Story = {
  name: "Detail · earlier checkpoint",
  args: { state: "older" },
};

export const OlderPhone: Story = {
  name: "Detail · earlier checkpoint on a phone",
  args: { state: "older", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const First: Story = {
  name: "Before the first checkpoint",
  args: { state: "first" },
};

export const FirstPhone: Story = {
  name: "Before the first checkpoint on a phone",
  args: { state: "first", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneChapter: Story = {
  name: "One chapter",
  args: { state: "one" },
};

export const OneChapterPhone: Story = {
  name: "One chapter on a phone",
  args: { state: "one", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TwelveChapters: Story = {
  name: "12 chapters",
  args: { state: "twelve" },
};

export const TwelveChaptersPhone: Story = {
  name: "12 chapters on a phone",
  args: { state: "twelve", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ThirtyNineChapters: Story = {
  name: "39 chapters",
  args: { state: "long" },
};

export const ThirtyNineChaptersPhone: Story = {
  name: "39 chapters on a phone",
  args: { state: "long", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Caption: Story = {
  name: "Long chapter",
  args: { state: "caption" },
};

export const CaptionPhone: Story = {
  name: "Long chapter on a phone",
  args: { state: "caption", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeadEnd: Story = { name: "Dead end", args: { state: "dead-end" } };

export const DeadEndPhone: Story = {
  name: "Dead end on a phone",
  args: { state: "dead-end", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoFiles: Story = {
  name: "No files yet",
  args: { state: "no-files" },
};

export const NoFilesPhone: Story = {
  name: "No files yet on a phone",
  args: { state: "no-files", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OneFile: Story = { name: "One file", args: { state: "one-file" } };

export const OneFilePhone: Story = {
  name: "One file on a phone",
  args: { state: "one-file", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NineFiles: Story = {
  name: "Nine files",
  args: { state: "nine-files" },
};

export const NineFilesPhone: Story = {
  name: "Nine files on a phone",
  args: { state: "nine-files", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Files: Story = {
  name: "Latest files open",
  args: { state: "files" },
};

export const DownloadOnly: Story = {
  name: "Download-only file",
  args: { state: "download-only" },
};

export const DownloadOnlyPhone: Story = {
  name: "Download-only file on a phone",
  args: { state: "download-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FilesPhone: Story = {
  name: "Latest files open on a phone",
  args: { state: "files", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const File: Story = { name: "Crew FAQ open", args: { state: "file" } };

export const FilePhone: Story = {
  name: "Crew FAQ open on a phone",
  args: { state: "file", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Evidence: Story = {
  name: "Tested evidence open",
  args: { state: "evidence" },
};

export const EvidencePhone: Story = {
  name: "Tested evidence open on a phone",
  args: { state: "evidence", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Proposal: Story = {
  name: "Proposal",
  args: { state: "proposal" },
};

export const ProposalPhone: Story = {
  name: "Proposal on a phone",
  args: { state: "proposal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProposalOpen: Story = {
  name: "Proposal in review",
  args: { state: "proposal-open" },
};

export const ProposalOpenPhone: Story = {
  name: "Proposal in review on a phone",
  args: { state: "proposal-open", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProposalDecided: Story = {
  name: "Decided proposal",
  args: { state: "proposal-decided" },
};

export const ProposalDecidedPhone: Story = {
  name: "Decided proposal on a phone",
  args: { state: "proposal-decided", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestSent: Story = {
  name: "Suggestion · Sent",
  args: { state: "suggest-sent" },
};

export const SuggestSentPhone: Story = {
  name: "Suggestion · Sent on a phone",
  args: { state: "suggest-sent", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestPickedUp: Story = {
  name: "Suggestion · Picked up",
  args: { state: "suggest-picked-up" },
};

export const SuggestPickedUpPhone: Story = {
  name: "Suggestion · Picked up on a phone",
  args: { state: "suggest-picked-up", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestAddressed: Story = {
  name: "Suggestion · Addressed",
  args: { state: "suggest-addressed" },
};

export const SuggestAddressedPhone: Story = {
  name: "Suggestion · Addressed on a phone",
  args: { state: "suggest-addressed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestDeclined: Story = {
  name: "Suggestion · Declined",
  args: { state: "suggest-declined" },
};

export const SuggestDeclinedPhone: Story = {
  name: "Suggestion · Declined on a phone",
  args: { state: "suggest-declined", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestOutdated: Story = {
  name: "Suggestion · Outdated",
  args: { state: "suggest-outdated" },
};

export const SuggestOutdatedPhone: Story = {
  name: "Suggestion · Outdated on a phone",
  args: { state: "suggest-outdated", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const History: Story = { name: "History", args: { state: "history" } };

export const HistoryPhone: Story = {
  name: "History on a phone",
  args: { state: "history", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const FullScreen: Story = {
  name: "Full screen",
  args: { state: "full-screen" },
};

export const FullScreenPhone: Story = {
  name: "Full screen on a phone",
  args: { state: "full-screen", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Catchup: Story = {
  name: "Since you looked",
  args: { state: "catchup" },
};

export const CatchupPhone: Story = {
  name: "Since you looked on a phone",
  args: { state: "catchup", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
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

export const Removed: Story = {
  name: "Removed checkpoint",
  args: { state: "removed" },
};

export const RemovedPhone: Story = {
  name: "Removed checkpoint on a phone",
  args: { state: "removed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archived: Story = {
  name: "Archived space",
  args: { state: "archived" },
};

export const ArchivedPhone: Story = {
  name: "Archived space on a phone",
  args: { state: "archived", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Moved: Story = { name: "Moved task", args: { state: "moved" } };

export const MovedPhone: Story = {
  name: "Moved task on a phone",
  args: { state: "moved", phone: true },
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

export const Viewer: Story = { name: "Viewer", args: { state: "viewer" } };

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KeptVersion: Story = {
  name: "Kept version",
  args: { state: "kept-version" },
};

export const KeptVersionPhone: Story = {
  name: "Kept version on a phone",
  args: { state: "kept-version", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ExpiredVersion: Story = {
  name: "Version no longer kept",
  args: { state: "expired-version" },
};

export const ExpiredVersionPhone: Story = {
  name: "Version no longer kept on a phone",
  args: { state: "expired-version", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Pins: Story = {
  name: "Pin a task live view",
  args: { state: "working" },
};

export const PinsPhone: Story = {
  name: "Pin a task live view on a phone",
  args: { state: "working", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

const liveClipboard = trackClipboardRefusal();

export const TaskLiveLinkCopyRefused: Story = {
  name: "Task live view link copy refused",
  args: { state: "default" },
  beforeEach: liveClipboard.beforeEach,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const href = routePath("task_live", {
      namespace: world.org.slug,
      space: "crew",
      key: "T-19",
    });
    const expected = new URL(href, sampleStoryWebBase("")).href;
    await userEvent.click(
      await page.findByRole("button", { name: "Live view options" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy link" }),
    );
    await expect(
      await page.findByLabelText("Live view link to copy by hand"),
    ).toHaveTextContent(expected);
    await expect(liveClipboard.writes).toEqual([expected]);
  },
};

export const ResultLiveView: Story = {
  name: "Crew FAQ result live view",
  args: { state: "default" },
};

export const ResultLiveViewPhone: Story = {
  name: "Crew FAQ result live view on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

function TaskLiveVisit() {
  const [present, setPresent] = useState(true);
  return (
    <>
      <Button
        onClick={() => {
          setPresent((open) => !open);
        }}
      >
        {present ? "Leave live view" : "Return to live view"}
      </Button>
      {present && <TaskLiveStory state="open-question" />}
    </>
  );
}

export const HeldAnswerSurvivesDeparture: Story = {
  name: "A held Task Live answer survives departure",
  render: () => <TaskLiveVisit />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /Publish together/u }),
    );
    await expect(
      await page.findByRole("button", { name: "Undo" }),
    ).toBeVisible();
    await userEvent.click(
      page.getByRole("button", { name: "Leave live view" }),
    );
    await expect(
      page.queryByRole("button", { name: "Undo" }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      page.getByRole("button", { name: "Return to live view" }),
    );
    await waitFor(
      async () => {
        await expect(
          page.queryByRole("button", { name: "Undo" }),
        ).not.toBeInTheDocument();
      },
      { timeout: 12_000 },
    );
    const question = within(
      await page.findByRole("article", { name: /Should I publish/u }),
    );
    const receipt = await question.findByRole("status");
    await expect(receipt).toHaveTextContent("Elena Ortiz answered");
    await expect(receipt).toHaveTextContent("Publish together");
    await expect(receipt).toHaveTextContent("on the web");
    await expect(
      question.queryByRole("button", { name: /Publish together/u }),
    ).not.toBeInTheDocument();
  },
};

export const ViewerCannotAnswer: Story = {
  name: "A Task Live viewer cannot answer the current request",
  args: { state: "viewer", addressedRequest: "R-19" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("heading", { name: "Help center page" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: /Publish together/u }),
    ).not.toBeInTheDocument();
  },
};

const looking = [
  "Elena Ortiz",
  "Elena Ortiz",
  "Miles Carter",
  "Harper Lin",
  "Jordan Reyes",
  "Sam Okafor",
].map((name, index) => ({
  id: String(index),
  name,
  initials: name.charAt(0),
  detail:
    name === "Elena Ortiz" ? `elena${index === 0 ? "" : ".o"}` : undefined,
}));
const released = (override: Partial<TaskLiveScene>) => ({
  state: "working" as const,
  scene: { ...taskLiveSample("working"), ...override },
});
const firstChapter = (
  state: "loading" | "unavailable" | { retry: () => void },
) =>
  released({
    chapters: taskLiveSample("working").chapters.map(
      (chapter, index, { length }) =>
        index === length - 1 ? { ...chapter, records: [], state } : chapter,
    ),
  });
const phoneViewport = { viewport: { value: "phone", isRotated: false } };

export const SixLooking: Story = {
  name: "Six looking, two with one name",
  args: released({ presence: looking }),
};
export const SixLookingPhone: Story = {
  name: "Six looking on a phone",
  args: { ...released({ presence: looking }), phone: true },
  globals: phoneViewport,
};
export const NobodyLooking: Story = {
  name: "Nobody else looking",
  args: released({ presence: [] }),
};
export const ChapterLoading: Story = {
  name: "Chapter loading",
  args: { ...firstChapter("loading"), phone: true },
  globals: phoneViewport,
};
export const ChapterFailed: Story = {
  name: "Chapter failed to load",
  args: { ...firstChapter({ retry: () => {} }), phone: true },
  globals: phoneViewport,
};
export const ChapterUnavailable: Story = {
  name: "Chapter unavailable",
  args: { ...firstChapter("unavailable"), phone: true },
  globals: phoneViewport,
};
export const OfflineKept: Story = {
  name: "Updates paused offline",
  args: released({
    notice: { kind: "offline", text: "Can’t update this page." },
  }),
};

import type { Chapter } from "../goals/live-view/records";
import type { ShelfFile } from "../goals/live-view/task-checkpoint";
import { agent, world } from "./world";

const harbor = agent("harbor");
if (!harbor)
  throw new Error("The task road needs the agent writing the draft.");

const reviewTask = world.tasks.find(({ key }) => key === "T-19");
const [faqTitle, launchTitle] = reviewTask?.files ?? [];
if (!reviewTask || !faqTitle || !launchTitle)
  throw new Error(
    "The task road needs the FAQ and launch email to show its supporting files.",
  );

const roadTask = world.tasks.find(({ key }) => key === "T-53");
if (!roadTask) throw new Error("The task road needs the Help center task.");

const { title: taskTitle, now: currentTitle } = roadTask;
const enlargedTitle = "地域ごとのプランの上限とサポート条件を確認する";
const questionTitle = "Publish the answers together?";
const checkpointTime = "10:41 AM";
const earlierTitles = [
  "Found where readers look for plan limits",
  "Checked the help center against the plan",
];

const files: readonly ShelfFile[] = [
  {
    id: "faq",
    title: faqTitle,
    preview: { kind: "cover", file: { kind: "document" } },
  },
  {
    id: "launch",
    title: launchTitle,
    preview: { kind: "cover", file: { kind: "email" } },
  },
  {
    id: "draft",
    title: taskTitle,
    draft: true,
    preview: { kind: "cover", file: { kind: "document", draft: true } },
  },
  {
    id: "plan-link",
    title: "Crew plan sheet",
    preview: { kind: "cover", file: { kind: "link", monogram: "R" } },
    ...(world.people[0]
      ? { cantOpenNotice: `${world.people[0].name} can’t open this · Nov 18` }
      : {}),
  },
];

const childTasks = [
  {
    id: "44",
    title: "Check article links",
    headline: "Four links opened",
    status: "Done",
  },
  {
    id: "45",
    title: "Check regional limits",
    headline: "Needs the regional plan sheet",
    status: "Waiting",
  },
  {
    id: "46",
    title: "Check support wording",
    headline: "Permissions blocked the check",
    status: "Failed",
  },
  {
    id: "47",
    title: "Proofread the Help Center draft",
    headline: "Live draft open",
    status: "Working",
  },
];

export const taskRoadStoryData = {
  task: {
    title: taskTitle,
    enlargedTitle,
    elapsed: roadTask.age,
    attempt: 1,
    liveHref: `/${world.org.slug}/${roadTask.space}/tasks/${roadTask.key}/live`,
    detail: "Started 9:58 AM",
    doneSteps: 4,
  },
  actor: { name: harbor.name, harness: harbor.harness, tint: harbor.tint },
  enlargedActor: { name: "佐藤 美咲", initials: "佐" },
  files,
  supportingFiles: 2,
  proposal: {
    title: "Knowledge change",
    target: "Crew plans › Support by tier",
  },
  request: {
    title: questionTitle,
    answer: "Publish together",
    enlargedAmount: "$1,240,000.00",
    position: 1,
    total: 1,
  },
  checkpoint: {
    event: `${harbor.name} opened the draft`,
    date: checkpointTime,
    tally: "1 check",
  },
  record: {
    title: questionTitle,
    documentTitle: faqTitle,
    row: {
      title: currentTitle,
      line: `${harbor.name} · ${checkpointTime}`,
    },
  },
};

export function taskRoadStoryChapters(
  checkpoints: number,
  { beforeFirst, enlarged }: { beforeFirst?: boolean; enlarged?: boolean },
): readonly Chapter[] {
  return Array.from({ length: checkpoints }, (_, index) => {
    const live = index === checkpoints - 1;
    return {
      id: String(index + 1),
      name: beforeFirst
        ? "Starting · since 9:58 AM"
        : live
          ? enlarged
            ? enlargedTitle
            : currentTitle
          : (earlierTitles[index % earlierTitles.length] ?? currentTitle),
      dates: checkpointTime,
      tasksDone: 0,
      notes: 0,
      things: [],
      live,
    };
  });
}

export function taskRoadStoryChildren(checkpoints: number) {
  return childTasks.map(({ id, ...task }) => ({
    id,
    chapter: String(checkpoints),
    ...task,
  }));
}

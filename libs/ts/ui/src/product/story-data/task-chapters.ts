import type {
  ChapterSpineChapter,
  ChapterSpineEvent,
  ChapterSpineHistory,
} from "../tasks/chapter-spine";
import { person, world } from "./world";

function task(key: string) {
  const found = world.tasks.find((record) => record.key === key);
  if (!found)
    throw new Error(
      "A chapter needs the shared task whose checkpoints it shows.",
    );
  return found;
}

function action(id: string, text: string, when: string): ChapterSpineEvent {
  const actor = person(id);
  if (!actor)
    throw new Error(
      "A chapter's person mark needs a name and initials from the sample cast.",
    );
  return {
    kind: "action",
    actor: actor.name,
    initials: actor.initial,
    action: text,
    when,
  };
}

export const refundTask = task("T-41");
export const refundStarted = "Nov 20";
export const refundDone = "Done in 1 d";
export const refundCheckpointHeadline = "Drafted 11 refunds";
export const refundWaiting = {
  kind: "waiting",
  who: world.me.name,
  viewer: world.me.name,
} satisfies ChapterSpineEvent;
export const refundAnswered = action("elena", "answered", "10:24");

export const refundChapters: readonly ChapterSpineChapter[] = [
  {
    number: 1,
    when: refundStarted,
    headline: "Pulled 24 orders",
    counts: { checks: 1, notes: 1 },
  },
  {
    number: 2,
    when: refundStarted,
    headline: "Asked about order #4821",
    event: refundWaiting,
  },
  {
    number: 3,
    when: "Today",
    headline: refundTask.now,
    state: "live",
    counts: { checks: 2, files: 1, notes: 2 },
  },
];

export const completedRefundChapters: readonly ChapterSpineChapter[] = [
  ...refundChapters.map((chapter) => {
    if (chapter.number === 2) return { ...chapter, event: refundAnswered };
    if (chapter.state === "live")
      return { ...chapter, state: "closed" as const };
    return chapter;
  }),
  { number: 4, when: "Today", headline: refundCheckpointHeadline },
  { when: "Today · 10:26", headline: `Ended · ${refundDone}`, state: "ended" },
];

export const welcomeTask = task("T-47");
export const welcomeChapters: readonly ChapterSpineChapter[] = [
  { number: 1, when: "Today", headline: welcomeTask.now, state: "live" },
];

export const partnerTask = task("T-29");
export const partnerChapters: readonly ChapterSpineChapter[] = [
  {
    number: 1,
    when: "Nov 19",
    headline: "Read the partner list",
    event: action("miles", "shared crew-launch-preview.key", "Nov 18"),
  },
  { number: 2, when: "Nov 20", headline: "Drafted the kit pages" },
  {
    when: "Nov 20",
    headline: "Stopped: can't open crew-launch-preview.key",
    state: "failed",
  },
];

export const reconciliationTask = {
  key: "T-49",
  title:
    "Reconcile each vendor invoice from October against the bank export and flag all mismatches",
};
export const reconciliationEarlier: ChapterSpineHistory = {
  when: "Oct 23–Nov 17",
  chapters: Array.from({ length: 26 }, (_, index) => {
    const number = index + 1;
    const stopped = number === 14;
    return {
      number,
      when:
        index < 9 ? `Oct ${String(23 + index)}` : `Nov ${String(index - 8)}`,
      headline: stopped
        ? "Stopped: bank export timed out"
        : `Matched invoice batch ${String(number)}`,
      state: stopped ? "failed" : "closed",
    };
  }),
};
export const reconciliationChapters: readonly ChapterSpineChapter[] = [
  { number: 27, when: "Nov 18", headline: "Matched invoice batch 27" },
  {
    number: 28,
    when: "Nov 19",
    headline: "Asked about Überweisung an Müller GmbH",
    event: action("dana", "answered", "Nov 19"),
  },
  { number: 29, when: "Nov 20", headline: "Matched invoice batch 29" },
  {
    number: 30,
    when: "Today",
    headline:
      "Matching Überweisung an Müller GmbH for $1,240,000.00 against 請求書の確認 and 99+ open invoices",
    state: "live",
  },
];

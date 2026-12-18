import {
  ArrowUp,
  Ban,
  Check,
  CircleSlash,
  RotateCcw,
  Square,
  SquareCheck,
  Timer,
  type LucideIcon,
} from "lucide-react";
import type { ComponentProps } from "react";
import { Agent, type Tone } from "@lorebay/ui/space-list";
import type { Task, TaskStatus } from "./tasks-list-model";
import css from "./tasks-list-view.module.css";

export const stylesFor: Record<
  TaskStatus,
  {
    glyph: LucideIcon;
    word: string;
    tone: Tone;
    statusTone: "off" | "risk" | "on" | "quiet";
  }
> = {
  waiting: {
    glyph: ArrowUp,
    word: "Waiting on a person",
    tone: "quiet",
    statusTone: "quiet",
  },
  "to review": {
    glyph: SquareCheck,
    word: "To review",
    tone: "quiet",
    statusTone: "quiet",
  },
  failed: {
    glyph: CircleSlash,
    word: "Failed",
    tone: "risk",
    statusTone: "off",
  },
  quiet: { glyph: Timer, word: "Quiet", tone: "quiet", statusTone: "quiet" },
  returned: {
    glyph: RotateCcw,
    word: "Returned",
    tone: "risk",
    statusTone: "risk",
  },
  working: { glyph: Square, word: "Working", tone: "good", statusTone: "on" },
  planned: {
    glyph: Square,
    word: "Planned",
    tone: "quiet",
    statusTone: "quiet",
  },
  delivered: {
    glyph: SquareCheck,
    word: "Delivered",
    tone: "good",
    statusTone: "on",
  },
  accepted: { glyph: Check, word: "Accepted", tone: "good", statusTone: "on" },
  declined: {
    glyph: SquareCheck,
    word: "Declined",
    tone: "quiet",
    statusTone: "quiet",
  },
  done: { glyph: SquareCheck, word: "Done", tone: "good", statusTone: "on" },
  canceled: {
    glyph: Ban,
    word: "Canceled",
    tone: "quiet",
    statusTone: "quiet",
  },
};

export function isWaitingOnReader(
  task: Pick<Task, "waiter" | "waiterId">,
  currentReader?: string,
  readerId?: string,
) {
  if (task.waiterId && readerId) return task.waiterId === readerId;
  return !!currentReader && task.waiter === currentReader;
}

export function statusWord(
  task: Task,
  currentReader?: string,
  readerId?: string,
) {
  const reader = isWaitingOnReader(task, currentReader, readerId);
  const recipient = task.waiter?.split(" ")[0];
  if (task.status === "waiting")
    return "Waiting on " + (reader ? "you" : (recipient ?? "someone"));
  return stylesFor[task.status].word;
}

export function taskTone(task: Task) {
  return task.mayReview && task.status !== "accepted"
    ? "attention"
    : stylesFor[task.status].tone;
}

export function TaskMark({ task }: { task: Task }) {
  const Glyph = stylesFor[task.status].glyph;
  return (
    <span
      className={css.taskMark}
      data-state={task.status}
      data-tone={taskTone(task)}
    >
      <Glyph aria-hidden="true" />
    </span>
  );
}

export function TaskAgent(props: ComponentProps<typeof Agent>) {
  return (
    <span className={css.scaledAgent}>
      <Agent {...props} />
    </span>
  );
}

export function longAge(age?: string) {
  return age
    ?.replace(
      /(\d+) d$/,
      (_, value) => String(value) + (value === "1" ? " day" : " days"),
    )
    .replace(
      /(\d+) h$/,
      (_, value) => String(value) + (value === "1" ? " hour" : " hours"),
    );
}

export function oldestWait(tasks: readonly Task[]) {
  const oldest = tasks.reduce<Task | undefined>(
    (current, task) =>
      !current || (task.minutes ?? 0) > (current.minutes ?? 0) ? task : current,
    undefined,
  );
  return oldest?.age ? "oldest " + String(longAge(oldest.age)) : undefined;
}

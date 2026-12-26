import type { Translate } from "@lorebay/ui/messages";
import type { Formats } from "@lorebay/ui/format";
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
import { harnessNamedBy, resolveHarness } from "@lorebay/ui/harness-logo";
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
    word: "Done",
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
  task: Pick<Task, "waiter" | "waiterId"> &
    Partial<Pick<Task, "status" | "requests">>,
  currentReader?: string,
  readerId?: string,
) {
  if (task.waiterId && readerId) return task.waiterId === readerId;
  const forReader =
    task.status === "waiting"
      ? task.requests?.find(({ blocking }) => blocking !== false)?.forReader
      : undefined;
  if (forReader !== undefined) return forReader;
  return !!currentReader && task.waiter === currentReader;
}

export function isTaskStatus(value: string) {
  return Object.hasOwn(stylesFor, value);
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

export function taskQuietWords(task: Task) {
  return task.status === "quiet" ? task.quietFlag || undefined : undefined;
}

export function localizedStatus(
  t: Translate,
  task: Task,
  reader?: string,
  readerId?: string,
) {
  const quiet = taskQuietWords(task);
  if (quiet) return quiet;
  if (task.status === "waiting") {
    if (isWaitingOnReader(task, reader, readerId))
      return t("web.tasks.appearance.waitingYou");
    const recipient = task.waiter && taskFirstName(task.waiter);
    return recipient
      ? t("web.tasks.appearance.waitingFor", {
          name: `\u2068${recipient}\u2069`,
        })
      : t("web.tasks.appearance.waitingSomeone");
  }
  return taskStatusLabel(t, task.status);
}

export function taskStatusLabel(t: Translate, status: TaskStatus) {
  return t("web.tasks.appearance.status", {
    state: status === "to review" ? "toReview" : status,
  });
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

export function taskFirstName(name: string) {
  return /[\p{Letter}&&\p{Script=Latin}]/v.test(name) &&
    !/[\p{Letter}&&\P{Script=Latin}]/v.test(name)
    ? (name.split(" ")[0] ?? name)
    : name;
}

export function spokenAgent(t: Translate, { agent, agentInfo }: Task) {
  const name = `\u2068${agent}\u2069`;
  return agentInfo?.harness && !harnessNamedBy(agent, agentInfo.harness)
    ? t("web.tasks.appearance.agentHarness", {
        agent: name,
        harness: resolveHarness(agentInfo.harness).name,
      })
    : name;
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

export function oldestWait(
  tasks: readonly Task[],
  options?: {
    more?: boolean;
    readerId?: string;
    t?: Translate;
    format?: Formats;
  },
) {
  let oldest: { minutes: number; age: string } | undefined;
  for (const task of tasks) {
    if (
      typeof task.minutes !== "number" ||
      !Number.isFinite(task.minutes) ||
      !task.age
    )
      continue;
    if (!oldest || task.minutes > oldest.minutes) {
      oldest = { minutes: task.minutes, age: task.age };
    }
  }
  if (!oldest) return undefined;
  const first = tasks[0];
  const nonReaderFirst = Boolean(
    first?.waiterId && options?.readerId && first.waiterId !== options.readerId,
  );
  const uncertain = Boolean(options?.more && !nonReaderFirst);
  if (options?.t && options.format) {
    const { t, format } = options;
    return t("web.tasks.appearance.oldestWait", {
      uncertain: uncertain ? "yes" : "no",
      age: format.age(oldest.minutes, "words"),
    });
  }
  const label = `oldest ${String(longAge(oldest.age))}`;
  return uncertain ? `${label} or more` : label;
}

export function singleQueueReviews(
  reviews: readonly Task[],
  {
    served,
    more,
    reader,
    readerId,
  }: {
    served: boolean;
    more: boolean;
    reader: string;
    readerId?: string;
  },
) {
  if (!reviews.length) return false;
  const first = reviews[0];
  if (more) {
    return Boolean(first?.waiterId && readerId && first.waiterId !== readerId);
  }
  if (served) {
    if (!readerId) return false;
    const buckets = reviews.map((task) => task.waiterId === readerId);
    return buckets.every((bucket) => bucket === buckets[0]);
  }
  const buckets = reviews.map((task) =>
    isWaitingOnReader(task, reader, readerId),
  );
  return buckets.every((bucket) => bucket === buckets[0]);
}

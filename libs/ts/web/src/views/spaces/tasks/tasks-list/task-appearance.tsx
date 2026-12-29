import type { Translate } from "@lorebay/ui/messages";
import type { Formats } from "@lorebay/ui/format";
import {
  Ban,
  Circle,
  CircleCheck,
  CircleX,
  Eye,
  Hand,
  Hourglass,
  LoaderCircle,
  Moon,
  OctagonPause,
  RotateCcw,
  ShieldCheck,
  type LucideIcon,
} from "lucide-react";
import type { ComponentProps } from "react";
import { harnessNamedBy, resolveHarness } from "@lorebay/ui/harness-logo";
import { Agent, type Tone } from "@lorebay/ui/space-list";
import {
  WAIT_AGE_MIN_MINUTES,
  type Task,
  type TaskStatus,
} from "./tasks-list-model";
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
    glyph: Hand,
    word: "Waiting on a person",
    tone: "quiet",
    statusTone: "quiet",
  },
  "to review": {
    glyph: Eye,
    word: "To review",
    tone: "quiet",
    statusTone: "quiet",
  },
  failed: {
    glyph: CircleX,
    word: "Failed",
    tone: "risk",
    statusTone: "off",
  },
  quiet: { glyph: Moon, word: "Quiet", tone: "quiet", statusTone: "quiet" },
  returned: {
    glyph: RotateCcw,
    word: "Returned",
    tone: "quiet",
    statusTone: "risk",
  },
  working: {
    glyph: LoaderCircle,
    word: "Working",
    tone: "good",
    statusTone: "on",
  },
  planned: {
    glyph: Circle,
    word: "Planned",
    tone: "quiet",
    statusTone: "quiet",
  },
  delivered: {
    glyph: CircleCheck,
    word: "Done",
    tone: "good",
    statusTone: "on",
  },
  accepted: {
    glyph: CircleCheck,
    word: "Accepted",
    tone: "good",
    statusTone: "on",
  },
  declined: {
    glyph: CircleCheck,
    word: "Declined",
    tone: "quiet",
    statusTone: "quiet",
  },
  done: {
    glyph: CircleCheck,
    word: "Done",
    tone: "good",
    statusTone: "on",
  },
  canceled: {
    glyph: Ban,
    word: "Canceled",
    tone: "quiet",
    statusTone: "quiet",
  },
};

/** Requires both IDs to be present; never falls back to matching display names. */
export function isWaitingOnReader(
  task: Pick<Task, "waiter" | "waiterId">,
  _currentReader?: string,
  readerId?: string,
) {
  return Boolean(task.waiterId && readerId && task.waiterId === readerId);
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

export type TaskMarkVisual =
  | "question"
  | "approval"
  | "result"
  | "failed"
  | "quiet"
  | "waiting_other"
  | "blocked"
  | "returned"
  | "working"
  | "planned"
  | "done"
  | "canceled";

const markIcons: Record<TaskMarkVisual, LucideIcon> = {
  question: Hand,
  approval: ShieldCheck,
  result: Eye,
  failed: CircleX,
  quiet: Moon,
  waiting_other: Hourglass,
  blocked: OctagonPause,
  returned: RotateCcw,
  working: LoaderCircle,
  planned: Circle,
  done: CircleCheck,
  canceled: Ban,
};

export type TaskWithRequestKind = Task & {
  waitingRequestKind?: string;
};

export function taskMarkVisual(
  task: TaskWithRequestKind,
  readerId?: string,
): { visual: TaskMarkVisual; tone: "attention" | "danger" | "good" | "quiet" } {
  if (task.displayGroup) {
    switch (task.displayGroup) {
      case "waiting_on_you":
        if (task.status === "to review") {
          return { visual: "result", tone: "attention" };
        }
        return {
          visual:
            task.waitingRequestKind === "approval" ? "approval" : "question",
          tone: "attention",
        };
      case "needs_a_look":
        if (task.status === "failed") {
          return { visual: "failed", tone: "danger" };
        }
        if (task.blocker) {
          return { visual: "blocked", tone: "quiet" };
        }
        if (task.status === "quiet") {
          return { visual: "quiet", tone: "quiet" };
        }
        if (task.status === "returned") {
          return { visual: "returned", tone: "quiet" };
        }
        return { visual: "waiting_other", tone: "quiet" };
      case "working":
        return { visual: "working", tone: "good" };
      case "planned":
        return { visual: "planned", tone: "quiet" };
      case "done":
        return {
          visual: task.status === "canceled" ? "canceled" : "done",
          tone: "quiet",
        };
    }
  }
  const onReader = isWaitingOnReader(task, undefined, readerId);
  if (task.status === "to review" || task.group === "review") {
    return onReader || task.mayReview
      ? { visual: "result", tone: "attention" }
      : { visual: "waiting_other", tone: "quiet" };
  }
  if (task.status === "waiting" || task.group === "waiting") {
    if (onReader) {
      return {
        visual:
          task.waitingRequestKind === "approval" ? "approval" : "question",
        tone: "attention",
      };
    }
    return { visual: "waiting_other", tone: "quiet" };
  }
  if (task.status === "quiet") {
    return { visual: "quiet", tone: "quiet" };
  }
  if (task.status === "failed") {
    return { visual: "failed", tone: "danger" };
  }
  if (task.blocker) {
    return { visual: "blocked", tone: "quiet" };
  }
  if (task.status === "returned" || task.group === "returned") {
    return { visual: "returned", tone: "quiet" };
  }
  if (task.status === "canceled" || task.group === "canceled") {
    return { visual: "canceled", tone: "quiet" };
  }
  if (
    task.group === "done" ||
    task.status === "done" ||
    task.status === "accepted" ||
    task.status === "delivered" ||
    task.status === "declined"
  ) {
    return { visual: "done", tone: "quiet" };
  }
  if (task.status === "planned" || task.group === "planned") {
    return { visual: "planned", tone: "quiet" };
  }
  return { visual: "working", tone: "good" };
}

export function taskTone(task: Task) {
  return task.mayReview && task.status !== "accepted"
    ? "attention"
    : stylesFor[task.status].tone;
}

export function TaskMark({
  task,
  readerId,
}: {
  task: TaskWithRequestKind;
  readerId?: string;
}) {
  const { visual, tone } = taskMarkVisual(task, readerId);
  const Glyph = markIcons[visual];
  return (
    <span className={css.taskMark} data-state={visual} data-tone={tone}>
      <Glyph size={18} strokeWidth={1.75} aria-hidden="true" />
    </span>
  );
}

/** Shows how long a task has waited once it is at least one full day (1440 minutes). */
export function waitDurationOverDay(
  task: Pick<Task, "minutes">,
  format: Formats,
): string | undefined {
  if (
    typeof task.minutes !== "number" ||
    !Number.isFinite(task.minutes) ||
    task.minutes < WAIT_AGE_MIN_MINUTES
  ) {
    return undefined;
  }
  return format.age(task.minutes, "words");
}

/** Parses server blocker text into a short display name and whether the blocker failed. */
export function parseBlockerText(
  blocker: string | undefined,
): { target?: string; failed: boolean } | undefined {
  if (!blocker) return undefined;
  const trimmed = blocker.trim();
  if (!trimmed) return undefined;
  const failed = /·\s*failed$/iu.test(trimmed);
  const withoutSuffix = trimmed.replace(/\s*·\s*(failed|canceled)$/iu, "");
  const withoutPrefix = withoutSuffix.replace(/^Blocked by\s+/iu, "").trim();
  // Keep keys out of list rows; show plain "Blocked" when the server gave only a task key.
  const isBareKey = /^[A-Z]+-\d+$/u.test(withoutPrefix);
  return {
    target: !isBareKey && withoutPrefix ? withoutPrefix : undefined,
    failed,
  };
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
  return agentInfo?.harness &&
    !harnessNamedBy(agentInfo.bareName ?? agent, agentInfo.harness)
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

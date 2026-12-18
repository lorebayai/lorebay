import type {
  TaskCheckpoint,
  TaskDetail,
  TaskFile,
  TaskResult,
} from "../../api/tasks";
import { noticeDate } from "../../tables/notice-change";
import { ageText } from "../../views/spaces/requests/request";
import {
  fileNameKind,
  fileWarning,
  type FileRecord,
} from "../../views/spaces/tasks/task-page/files-model";
import type { HistoryChapter } from "../../views/spaces/tasks/task-page/history/history";
import type {
  Fact,
  Scene,
  TaskActor,
} from "../../views/spaces/tasks/task-page/model";
import type { TaskPageViewProps } from "../../views/spaces/tasks/task-page/task-page-view";
import type { NowContent } from "../../views/spaces/tasks/task-page/views";
import {
  longAge,
  stylesFor,
} from "../../views/spaces/tasks/tasks-list/task-appearance";

type WaitingRequest = TaskDetail["waiting_requests"][number];

/** The reader's role in the task's space. */
export interface TaskSpaceAccess {
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
}

/** When the page was read, and the zone it draws dates in. */
export interface TaskClock {
  now: number;
  timeZone: string;
}

/** Compares person IDs: two people can share a name. */
function isTaskSponsor(task: TaskDetail, reader: string | undefined) {
  return reader !== undefined && task.person_id === reader;
}

export function canActInSpace({ role }: TaskSpaceAccess) {
  return Boolean(role) && role !== "viewer";
}

function isAbandoned({ state, flags }: TaskDetail) {
  return flags.some(({ kind }) =>
    state === "working"
      ? kind === "quiet" || kind === "claim_lapsed"
      : state === "planned" && kind === "not_started",
  );
}

export function canCancelTask(
  task: TaskDetail,
  reader: string | undefined,
  space: TaskSpaceAccess,
) {
  return (
    isAbandoned(task) &&
    (space.role === "owner" ||
      space.role === "admin" ||
      (isTaskSponsor(task, reader) && canActInSpace(space)))
  );
}

/** A returned plan keeps the agent that let it go, which may act for someone else. */
function agentName(task: TaskDetail) {
  return task.state === "planned"
    ? (task.planner_agent_name ?? task.agent_name)
    : (task.agent_name ?? task.planner_agent_name);
}

function stateActor(task: TaskDetail) {
  return task.state_changed_agent_name ?? task.state_changed_by;
}

function age(at: string, { now }: TaskClock) {
  const minutes = Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  return longAge(ageText(minutes)) ?? "";
}

function day(at: string, { now, timeZone }: TaskClock) {
  return noticeDate(at, timeZone, now);
}

function requestKind(kind: string) {
  const words = kind.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function waitFact(
  request: WaitingRequest,
  reader: string | undefined,
  clock: TaskClock,
): Fact {
  const waitsOnYou = Boolean(reader && request.waits_on?.id === reader);
  const person = request.waits_on?.name;
  const firstName = person?.split(" ")[0] ?? person;
  return {
    id: `wait-${request.id}`,
    label: "Waiting on",
    value: waitsOnYou ? "you" : (firstName ?? "Not assigned yet"),
    sub: [
      request.key,
      requestKind(request.kind),
      age(request.asked_at, clock).replace(" ", "\u00a0"),
    ].join(" · "),
    keepSub: true,
    who: person,
  };
}

function oldestWaitingRequest(requests: readonly WaitingRequest[]) {
  return requests.reduce<WaitingRequest | undefined>(
    (first, request) =>
      first && Date.parse(first.asked_at) <= Date.parse(request.asked_at)
        ? first
        : request,
    undefined,
  );
}

function extraWaitingRequests(task: TaskDetail) {
  const oldest = oldestWaitingRequest(task.waiting_requests);
  return task.waiting_requests.length > 1 && oldest
    ? task.waiting_requests.filter(({ id }) => id !== oldest.id)
    : [];
}

function taskFacts(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
): Fact[] {
  const agent = agentName(task);
  const extraWaits = extraWaitingRequests(task);
  return [
    ...(agent
      ? [{ id: "agent", label: "Agent", value: agent, who: agent }]
      : []),
    ...extraWaits.map((request) => waitFact(request, reader, clock)),
  ];
}

type Status = Pick<
  Scene,
  "kind" | "tone" | "word" | "why" | "face" | "statusBy"
>;

/** A state with the person who set it when applicable, and the day. */
function settledStatus(
  task: TaskDetail,
  clock: TaskClock,
  kind: Scene["kind"],
  tone: Scene["tone"],
  verb: string,
  label: string,
): Status {
  const { word } = stylesFor[task.state];
  const person = task.state_changed_agent_name
    ? undefined
    : (task.state_changed_by ?? undefined);
  const on = day(task.state_changed_at, clock);
  return {
    kind,
    tone,
    word,
    why: person ? `${person} ${verb} it on ${on}` : `${label} on ${on}`,
    statusBy: person,
  };
}

function waitingStatus(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
): Status {
  const oldest = oldestWaitingRequest(task.waiting_requests);
  const status = {
    kind: "now",
    tone: "wait",
    word: stylesFor.waiting.word,
  } as const;
  if (!oldest)
    return {
      ...status,
      why: `Updated ${age(task.last_activity_at, clock)} ago`,
    };
  const more = extraWaitingRequests(task).length;
  const why = [
    `Asked ${age(oldest.asked_at, clock)} ago`,
    more > 0 &&
      `${String(more)} more ${more === 1 ? "request" : "requests"} waiting`,
  ]
    .filter(Boolean)
    .join(" · ");
  const person = oldest.waits_on;
  if (!person) return { ...status, why };
  if (person.id === reader) return { ...status, word: "Waiting on you", why };
  return {
    ...status,
    word: `Waiting on ${person.name.split(" ")[0] ?? person.name}`,
    face: person.name,
    why,
  };
}

function taskStatus(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
): Status {
  switch (task.state) {
    case "planned": {
      const { word } = stylesFor[task.state];
      const on = day(task.state_changed_at, clock);
      const reason = task.state_reason;
      return {
        kind: "planned",
        tone: "quiet",
        word,
        why: reason ? `Returned to Planned on ${on}: ${reason}` : `Since ${on}`,
      };
    }
    case "working":
      return {
        kind: "now",
        tone: "live",
        word: stylesFor.working.word,
        why: `Updated ${age(task.last_activity_at, clock)} ago`,
      };
    case "waiting":
      return waitingStatus(task, reader, clock);
    case "done":
      return settledStatus(
        task,
        clock,
        "delivered",
        "ok",
        "finished",
        "Finished",
      );
    case "failed":
      return settledStatus(task, clock, "failed", "off", "reported", "Ended");
    case "canceled":
      return settledStatus(
        task,
        clock,
        "canceled",
        "quiet",
        "canceled",
        "Ended",
      );
  }
}

function taskFile(
  file: TaskFile,
  task: TaskDetail,
  duplicateNames?: ReadonlySet<string>,
  fileHref?: (name: string) => string | undefined,
  fileThumbnail?: (file: {
    id: string;
    key: string;
    file_name: string;
  }) => string | undefined,
): FileRecord {
  const record = {
    id: file.id,
    spaceId: task.space.id,
    taskId: task.task_id,
  };
  if ("link" in file) {
    const { address, title } = file.link;
    return {
      ...record,
      title: title ?? address.replace(/^https?:[/\\]*/iu, ""),
      kind: "link",
      group: "links",
      summary: file.summary ?? "",
      host: URL.parse(address)?.host,
      url: address,
    };
  }
  const targetPath = duplicateNames?.has(file.file_name)
    ? file.key
    : `${task.key}/${file.file_name}`;
  const kind = fileNameKind(file.file_name);
  return {
    ...record,
    title: file.file_name,
    filename: file.file_name,
    href: fileHref?.(targetPath),
    thumbnail: kind === "image" ? fileThumbnail?.(file) : undefined,
    kind,
    group: file.role === "requested" ? "review" : "support",
    size: file.size,
    summary: file.summary,
    extracted: file.scanned,
  };
}

function taskChapter(
  checkpoint: TaskCheckpoint,
  { timeZone, now }: TaskClock,
): HistoryChapter {
  const clock = new Intl.DateTimeFormat("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  }).format(new Date(checkpoint.at));
  return {
    number: checkpoint.chapter,
    headline: checkpoint.headline,
    when: `${noticeDate(checkpoint.at, timeZone, now)}, ${clock}`,
    dateTime: checkpoint.at,
    author: checkpoint.agent.name,
    body: checkpoint.body ?? undefined,
    steps: checkpoint.steps ?? undefined,
  };
}

/** The server's latest checkpoint has no agent or steps; only a loaded checkpoint does. */
function latestCheckpoint(
  { latest_checkpoint: latest }: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
): Pick<NowContent, "headline" | "headlineBy" | "steps"> {
  if (!latest) return {};
  const loaded = checkpoints.find(({ at }) => at === latest.at);
  return {
    headline: latest.headline,
    headlineBy: loaded?.agent.name ?? null,
    steps: loaded?.steps
      ? { current: loaded.steps.done, total: loaded.steps.of }
      : undefined,
  };
}

function formatDeliverable(item: TaskResult["deliverables"][number]): string {
  if ("tombstone" in item) return `- ${item.key} — ${item.tombstone}`;
  if (item.link) return `- ${item.key} ${item.title} (${item.link.address})`;
  return `- ${item.key} ${item.title}`;
}

function formatDecision(item: TaskResult["decisions"][number]): string {
  const details = [
    item.reason,
    item.alternatives_ruled_out &&
      `alternatives ruled out: ${item.alternatives_ruled_out}`,
    item.dead_ends && `dead ends: ${item.dead_ends}`,
  ].filter(Boolean);
  return details.length > 0
    ? `- ${item.choice} — ${details.join("; ")}`
    : `- ${item.choice}`;
}

function formatVerified(item: TaskResult["verified"][number]): string {
  const base = `- ${item.key} ${item.what} (${item.state_line})`;
  return item.evidence ? `${base} — ${item.evidence}` : base;
}

function formatOpenNote(item: TaskResult["open"][number]): string {
  const prefix = item.kind === "watch_for" ? "Watch for: " : "";
  const suffix = item.if_happens ? `; if happens: ${item.if_happens}` : "";
  return `- ${prefix}${item.text}${suffix}`;
}

/** The structured result rendered as Markdown, or its headline when only that is present. */
function resultText(result: TaskResult | null) {
  if (!result) return undefined;
  const sections: string[] = [];
  if (result.deliverables.length > 0) {
    sections.push(
      `## Deliverables\n\n${result.deliverables.map(formatDeliverable).join("\n")}`,
    );
  }
  if (result.decisions.length > 0) {
    sections.push(
      `## Decisions\n\n${result.decisions.map(formatDecision).join("\n")}`,
    );
  }
  if (result.verified.length > 0) {
    const count = result.verified_count ? `${result.verified_count}\n\n` : "";
    sections.push(
      `## Verified\n\n${count}${result.verified.map(formatVerified).join("\n")}`,
    );
  }
  if (result.open.length > 0) {
    sections.push(`## Open\n\n${result.open.map(formatOpenNote).join("\n")}`);
  }
  if (result.next?.trim()) {
    sections.push(`## Next\n\n${result.next.trim()}`);
  }
  if (result.confidence) {
    sections.push(
      `## Confidence\n\n${result.confidence.level} — ${result.confidence.reason}`,
    );
  }
  if (sections.length > 0) return sections.join("\n\n");
  return result.headline?.trim() || undefined;
}

function taskContent(
  task: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
  result: string | undefined,
): TaskPageViewProps["content"] {
  switch (task.state) {
    case "planned":
      return { planned: {} };
    case "working":
    case "waiting":
      return {
        now: {
          ...latestCheckpoint(task, checkpoints),
          result,
          drafts: task.files.map((file) => {
            const record = taskFile(file, task);
            const { id, title, kind, size, host, url } = record;
            const unscanned = Boolean(fileWarning(record));
            return { id, label: title, kind, size, unscanned, host, url };
          }),
        },
      };
    case "done":
      return { delivered: { markdown: result } };
    case "failed":
      return {
        failed: {
          failure: task.failure?.reason ?? task.state_reason ?? undefined,
          failureBy: task.failure?.source === "rule" ? null : stateActor(task),
          tried: task.failure?.tried ?? undefined,
          needs: task.failure?.needs ?? undefined,
          next: task.failure?.next ?? undefined,
          result,
        },
      };
    case "canceled":
      return {
        canceled: {
          actor: stateActor(task),
          // An agent's cancel keeps its words apart; its state reason is the server's phrase.
          why: task.cancel_reason?.words ?? task.state_reason ?? undefined,
          sideEffect: task.side_effects ?? undefined,
          result,
        },
      };
  }
}

/** A task as its page draws it, from the server's answers alone. */
export function projectTask(
  task: TaskDetail,
  {
    reader,
    clock,
    checkpoints,
    result,
    fileHref,
    fileThumbnail,
  }: {
    /** The reader's person ID, when the server gives it. */
    reader: string | undefined;
    clock: TaskClock;
    checkpoints: readonly TaskCheckpoint[];
    /** The result of the version on screen, or null before the first write. */
    result: TaskResult | null;
    fileHref?: (name: string) => string | undefined;
    fileThumbnail?: (file: {
      id: string;
      key: string;
      file_name: string;
    }) => string | undefined;
  },
) {
  const agent = agentName(task) ?? task.person;
  const isSponsor = isTaskSponsor(task, reader);
  const scene: Scene = {
    id: task.task_id,
    spaceId: task.space.id,
    key: task.key,
    title: task.title,
    space: task.space.slug,
    // The views say "you" where these names match, so a namesake never gets the sponsor's name.
    viewer: isSponsor ? task.person : "",
    sponsor: task.person,
    agent,
    status: task.state,
    ...taskStatus(task, reader, clock),
    facts: taskFacts(task, reader, clock),
    headline: result?.headline ?? undefined,
    comments: 0,
  };
  const agents = [
    task.agent_name,
    task.planner_agent_name,
    task.state_changed_agent_name,
    ...checkpoints.map(({ agent }) => agent.name),
  ].filter((name) => name !== null);
  const actors: Record<string, TaskActor> = Object.fromEntries(
    agents.map((name) => [name, { agent: true }]),
  );
  const storedNameCounts = new Map<string, number>();
  for (const file of task.files) {
    if ("link" in file) continue;
    storedNameCounts.set(
      file.file_name,
      (storedNameCounts.get(file.file_name) ?? 0) + 1,
    );
  }
  const duplicateNames = new Set<string>();
  for (const [name, count] of storedNameCounts) {
    if (count > 1) duplicateNames.add(name);
  }
  return {
    scene,
    isSponsor,
    actors,
    content: {
      ...taskContent(task, checkpoints, resultText(result)),
      history: checkpoints.map((checkpoint) => taskChapter(checkpoint, clock)),
    },
    files: task.files.map((file) =>
      taskFile(file, task, duplicateNames, fileHref, fileThumbnail),
    ),
    taskRecord: {
      created: day(task.created_at, clock),
      started: task.started_at ? day(task.started_at, clock) : undefined,
      ended: task.ended_at ? day(task.ended_at, clock) : undefined,
    },
  };
}

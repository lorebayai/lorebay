import type { TaskCheckpoint, TaskDetail, TaskFile } from "../../api/tasks";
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

function waitFact(request: WaitingRequest, clock: TaskClock): Fact {
  const person = request.waits_on?.name;
  return {
    id: `wait-${request.id}`,
    label: "Waiting on",
    value: person ?? "Not assigned yet",
    sub: [
      request.key,
      requestKind(request.kind),
      age(request.asked_at, clock).replace(" ", "\u00a0"),
    ].join(" · "),
    keepSub: true,
    who: person,
  };
}

function dayFact(
  id: string,
  label: string,
  at: string | null,
  clock: TaskClock,
): Fact[] {
  return at ? [{ id, label, value: day(at, clock), figure: "day" }] : [];
}

function taskFacts(task: TaskDetail, clock: TaskClock): Fact[] {
  const agent = agentName(task);
  return [
    ...(agent
      ? [{ id: "agent", label: "Agent", value: agent, who: agent }]
      : []),
    { id: "sponsor", label: "For", value: task.person, who: task.person },
    ...task.waiting_requests.map((request) => waitFact(request, clock)),
    ...dayFact("created", "Created", task.created_at, clock),
    ...dayFact("started", "Started", task.started_at, clock),
    ...dayFact("ended", "Ended", task.ended_at, clock),
    ...(task.result_version > 0
      ? [
          {
            id: "version",
            label: "Version",
            value: String(task.result_version),
            figure: "versions" as const,
          },
        ]
      : []),
  ];
}

type Status = Pick<
  Scene,
  "kind" | "tone" | "word" | "why" | "face" | "statusBy"
>;

/** A state with the person or agent who set it, and the day. */
function settledStatus(
  task: TaskDetail,
  clock: TaskClock,
  kind: Scene["kind"],
  tone: Scene["tone"],
  verb: string,
): Status {
  const { word } = stylesFor[task.state];
  const actor = stateActor(task) ?? undefined;
  const on = day(task.state_changed_at, clock);
  return {
    kind,
    tone,
    word,
    why: actor ? `${actor} ${verb} it on ${on}` : `Since ${on}`,
    statusBy: actor,
  };
}

function waitingStatus(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
): Status {
  const oldest = task.waiting_requests.reduce<WaitingRequest | undefined>(
    (first, request) =>
      first && Date.parse(first.asked_at) <= Date.parse(request.asked_at)
        ? first
        : request,
    undefined,
  );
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
  const more = task.waiting_requests.length - 1;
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
      const reason = task.state_reason;
      const verb = reason ? "returned" : "planned";
      const planned = settledStatus(task, clock, "planned", "quiet", verb);
      if (!reason) return planned;
      return {
        ...planned,
        why: planned.statusBy ? `${planned.why} · ${reason}` : reason,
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
      return settledStatus(task, clock, "delivered", "ok", "finished");
    case "failed":
      return settledStatus(task, clock, "failed", "off", "reported");
    case "canceled":
      return settledStatus(task, clock, "canceled", "quiet", "canceled");
  }
}

function taskFile(file: TaskFile, task: TaskDetail): FileRecord {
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
  return {
    ...record,
    title: file.file_name,
    filename: file.file_name,
    kind: fileNameKind(file.file_name),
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
          failure: task.state_reason ?? undefined,
          failureBy: stateActor(task),
          result,
        },
      };
    case "canceled":
      return {
        canceled: {
          actor: stateActor(task),
          why: task.state_reason ?? undefined,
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
  }: {
    /** The reader's person ID, when the server gives it. */
    reader: string | undefined;
    clock: TaskClock;
    checkpoints: readonly TaskCheckpoint[];
    /** The text of the version on screen. */
    result: string;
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
    facts: taskFacts(task, clock),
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
  return {
    scene,
    isSponsor,
    actors,
    content: {
      ...taskContent(task, checkpoints, result.trim() ? result : undefined),
      history: checkpoints.map((checkpoint) => taskChapter(checkpoint, clock)),
    },
    files: task.files.map((file) => taskFile(file, task)),
    taskRecord: {
      started: task.started_at ? day(task.started_at, clock) : undefined,
      ended: task.ended_at ? day(task.ended_at, clock) : undefined,
    },
  };
}

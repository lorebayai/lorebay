import type { AvatarStackPerson } from "@lorebay/ui/avatar";

import type { TaskDetail } from "../../api/tasks";
import { recordKey, type Outline, type Person } from "../../live/live-outline";
import { noticeDate } from "../../tables/notice-change";
import type {
  TaskLiveChapter,
  TaskLiveChild,
  TaskLiveFile,
  TaskLiveQuestion,
  TaskLiveRecord,
  TaskLiveScene,
} from "../../views/spaces/outlines/task-live-view/model";
import { initials } from "../../views/people/members/model";
import { ageText } from "../../views/spaces/requests/request";
import { longAge } from "../../views/spaces/tasks/tasks-list/task-appearance";
import { operationVerb } from "./inbox-projection";
import { projectTested, taskFile, type TaskClock } from "./task-projection";

type OutlineObject = Outline["objects"][number];
type OutlineFile = NonNullable<NonNullable<Outline["header"]>["files"]>[number];
type OutlineRequest = NonNullable<
  NonNullable<Outline["header"]>["waits"]
>[number];

/** The task as the outline's header last told it, over the page's first read. */
export function liveTask(
  detail: TaskDetail,
  index: Outline | null,
): TaskDetail {
  const header = index?.header;
  if (!header) return detail;
  return {
    ...detail,
    ...header.summary,
    parent: header.summary?.parent ?? detail.parent,
    started_at: header.started_at ?? detail.started_at,
    ended_at: header.ended_at === undefined ? detail.ended_at : header.ended_at,
    result: header.draft ?? detail.result,
    waiting_requests: (header.waits ?? []).map((request) => ({
      id: request.id,
      key: request.key ?? "",
      kind: request.kind,
      waits_on: request.waits_on,
      asked_at: request.created_at,
    })),
  };
}

export function liveRequests(index: Outline | null) {
  return index?.header?.waits ?? [];
}

function age(at: string, now: number) {
  const minutes = Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  return longAge(ageText(minutes)) ?? "";
}

function elapsed(from: string, to: number) {
  const minutes = Math.max(0, Math.floor((to - Date.parse(from)) / 60_000));
  const hours = Math.floor(minutes / 60);
  if (hours >= 24) return `${String(Math.floor(hours / 24))} d`;
  if (hours > 0) return `${String(hours)} h ${String(minutes % 60)} min`;
  return `${String(minutes)} min`;
}

function moment(at: string, { timeZone, now }: TaskClock) {
  const clock = new Intl.DateTimeFormat("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  }).format(new Date(at));
  return `${noticeDate(at, timeZone, now)}, ${clock}`;
}

function status(task: TaskDetail): TaskLiveScene["status"] {
  switch (task.state) {
    case "waiting":
      return "Waiting on a person";
    case "failed":
      return "Failed";
    case "canceled":
      return "Canceled";
    case "done":
      if (task.review === "declined") return "Declined";
      return task.review_request ? "To review" : "Done";
    default:
      return "Working";
  }
}

interface FileSource {
  task: TaskDetail;
  clock: TaskClock;
  download: (file: string, version: number) => string;
  fileHref: (name: string, version?: number) => string | undefined;
}

function fileRecord(file: OutlineFile, source: FileSource) {
  const { task, download, fileHref } = source;
  const link = file.link;
  return taskFile(
    link
      ? {
          id: file.id,
          summary: file.summary,
          link: { address: link.address, title: link.title ?? file.title },
        }
      : {
          id: file.id,
          key: file.key,
          agent_id: file.agent_id,
          agent_name: file.agent_name,
          file_name: file.title,
          summary: file.summary ?? "",
          role: file.role ?? "supporting",
          size: file.size ?? 0,
          scanned: file.scanned ?? false,
          version: file.version ?? 1,
          hash: file.hash ?? "",
          state: file.state ?? "final",
          created_at: file.created_at,
          completed_at: file.completed_at,
        },
    task,
    {
      fileHref,
      downloadUrl: (id, version) =>
        version === undefined ? undefined : { url: download(id, version) },
    },
  );
}

function shelfFiles(
  current: readonly OutlineFile[],
  objects: readonly OutlineObject[],
  source: FileSource,
): TaskLiveFile[] {
  return current
    .map((file): TaskLiveFile => {
      const versions = objects.flatMap((row) =>
        (row.kind === "file" || row.kind === "link_status") &&
        row.record.id === file.id &&
        row.record.version !== undefined
          ? [
              {
                version: row.record.version,
                chapter: String(row.chapter),
                record: fileRecord(row.record, source),
              },
            ]
          : [],
      );
      const link = file.link;
      return {
        ...fileRecord(file, source),
        draft: !link && file.state === "draft",
        asOf: link?.status_at && moment(link.status_at, source.clock),
        ...(link?.status && { summary: link.status }),
        versions: [
          ...new Map(versions.map((entry) => [entry.version, entry])).values(),
        ].sort((a, b) => a.version - b.version),
      };
    })
    .sort(
      (a, b) => Number(b.group === "review") - Number(a.group === "review"),
    );
}

function requestWording({ words, verb }: OutlineRequest) {
  if (words && "question" in words) return words.question;
  if (words && "action" in words) return words.action;
  if (words && "version" in words)
    return `Review version ${String(words.version)}`;
  return verb;
}

function record(
  row: OutlineObject,
  agent: string,
  clock: TaskClock,
): TaskLiveRecord | undefined {
  const base = {
    id: recordKey(row),
    revision: row.result_version ?? 1,
    when: moment(row.at, clock),
    actor: agent,
  };
  switch (row.kind) {
    case "request":
      return {
        ...base,
        kind: "event",
        actor: row.record.requester_agent_name ?? agent,
        title: requestWording(row.record),
        mark:
          row.record.words && "action" in row.record.words
            ? "Approval asked"
            : "Question asked",
      };
    case "outcome": {
      const { resolution, decided_by } = row.record;
      const asked = requestWording(row.record);
      const mark =
        (resolution && operationVerb(resolution.decision)) ?? "Resolved";
      // An approval's outcome only repeats its verb, so the action names it.
      const answer =
        resolution?.outcome === mark ? undefined : resolution?.outcome;
      return {
        ...base,
        kind: "answer",
        actor: resolution?.by?.name ?? decided_by ?? agent,
        title: answer ?? asked,
        mark,
        detail:
          [answer && `“${asked}”`, resolution?.channel]
            .filter(Boolean)
            .join(" · ") || undefined,
      };
    }
    case "request_link":
      return {
        ...base,
        kind: "event",
        title: `Sign-in asked in ${row.record}`,
      };
    case "decision":
      return {
        ...base,
        kind: "decision",
        title: row.record.choice,
        detail:
          [
            row.record.reason,
            row.record.alternatives_ruled_out &&
              `Ruled out: ${row.record.alternatives_ruled_out}`,
          ]
            .filter(Boolean)
            .join(" · ") || undefined,
        deadEnd: row.record.dead_ends ?? undefined,
      };
    case "verification":
      return {
        ...base,
        kind: "check",
        title: row.record.what,
        mark: row.record.state_line,
        detail: row.record.evidence ?? undefined,
      };
    case "verification_outcome":
      return {
        ...base,
        kind: "check",
        actor: row.record.by.name,
        title: row.record.note ?? (row.record.pass ? "Passed" : "Failed"),
        mark: row.record.pass ? "Passed" : "Failed",
        detail: row.record.evidence ?? undefined,
      };
    case "result":
      return {
        ...base,
        kind: "event",
        actor: row.record.agent_name,
        title:
          row.record.result.headline ??
          `Version ${String(row.record.version)} of the result`,
        mark: `Version ${String(row.record.version)}`,
      };
    case "verdict":
      return {
        ...base,
        kind: "event",
        actor: row.record.by.name,
        title: row.record.words,
        detail: row.record.reason ?? undefined,
      };
    case "file":
    case "link_status":
      return {
        ...base,
        kind: "file",
        actor: row.record.agent_name,
        title: row.record.title,
        fileId: row.record.id,
        mark:
          row.kind === "link_status"
            ? row.record.link?.status
            : row.record.version && row.record.version > 1
              ? `Version ${String(row.record.version)}`
              : undefined,
        detail: row.record.summary,
      };
    default:
      return undefined;
  }
}

export interface OpenChapter {
  number: number | undefined;
  body: Outline | null;
  state?: TaskLiveChapter["state"];
}

function sceneChapters(
  index: Outline | null,
  open: OpenChapter,
  agent: string,
  clock: TaskClock,
  chapterHref: (chapter: number) => string | undefined,
): TaskLiveChapter[] {
  const body = open.body;
  const headings = new Map(
    [...(index?.chapters ?? []), ...(body?.chapters ?? [])].map((chapter) => [
      chapter.number,
      chapter,
    ]),
  );
  // The open chapter is read whole; the index may hold only some of its records.
  const rows = [
    ...(index?.objects ?? []).filter(
      ({ chapter }) => !body || chapter !== open.number,
    ),
    ...(body?.objects ?? []),
  ];
  return [...headings.values()]
    .sort((a, b) => a.number - b.number)
    .map((chapter) => {
      const own = rows.filter((row) => row.chapter === chapter.number);
      const checkpoint = own.find((row) => row.kind === "checkpoint");
      return {
        id: String(chapter.number),
        title: chapter.headline,
        time: moment(chapter.at, clock),
        href: chapterHref(chapter.number),
        count: chapter.count,
        body:
          checkpoint?.kind === "checkpoint"
            ? (checkpoint.record.body ?? undefined)
            : undefined,
        records: own.flatMap((row) => record(row, agent, clock) ?? []),
        notes: own.flatMap((row) =>
          row.kind === "open_note" ? [row.record.text] : [],
        ),
        state: chapter.number === open.number ? open.state : undefined,
      };
    });
}

function questions(
  task: TaskDetail,
  requests: readonly OutlineRequest[],
  agent: string,
  clock: TaskClock,
): TaskLiveQuestion[] {
  return requests.map((request) => {
    const words = request.words;
    const title = requestWording(request);
    return {
      id: request.id,
      version: boundVersion(request),
      taskId: task.task_id,
      spaceId: task.space.id,
      title,
      short: title,
      asker: request.requester_agent_name ?? agent,
      answerer: request.waits_on?.name ?? "Not assigned yet",
      answererId: request.waits_on?.id,
      age: age(request.created_at, clock.now),
      why: (words && "why" in words ? words.why : undefined) ?? "",
      meanwhile: words?.meanwhile ?? "",
      fallback:
        words && "if_no_answer" in words ? words.if_no_answer?.text : undefined,
      chat: false,
      options: words && "options" in words ? words.options : [],
    };
  });
}

export function boundVersion({ decisions }: OutlineRequest) {
  const version = decisions[0]?.bound.version;
  return typeof version === "number" ? version : undefined;
}

function children(
  task: TaskDetail,
  index: Outline | null,
  open: OpenChapter,
  taskHref: (key: string) => string | undefined,
): TaskLiveChild[] {
  const planned = new Map<string, number>();
  for (const row of [...(index?.objects ?? []), ...(open.body?.objects ?? [])])
    if (row.kind === "child") planned.set(row.record.task_id, row.chapter);
  return (index?.header?.children ?? []).map((child) => ({
    id: child.task_id,
    key: child.key,
    spaceId: task.space.id,
    title: child.title,
    headline: child.latest_checkpoint?.headline ?? child.state_reason ?? "",
    status:
      child.state === "waiting"
        ? "Waiting"
        : child.state === "failed"
          ? "Failed"
          : child.state === "done" || child.state === "canceled"
            ? "Done"
            : "Working",
    chapter: String(planned.get(child.task_id) ?? ""),
    actor: child.agent_name ?? child.person,
    waitingOn: child.waiting_request?.waits_on?.name,
    href: taskHref(child.key),
  }));
}

function proposal(
  task: TaskDetail,
  index: Outline | null,
  href: string,
  requestHref: (key: string) => string | undefined,
): TaskLiveScene["proposal"] {
  const request = index?.header?.proposals?.[0];
  const words = request?.words;
  const first = words && "proposals" in words ? words.proposals[0] : undefined;
  if (!request || !first) return undefined;
  return {
    id: request.id,
    taskId: task.task_id,
    spaceId: task.space.id,
    title: "Knowledge change",
    target: first.target.key,
    effect: first.difference.join(" "),
    approver: request.waits_on?.name ?? "Not assigned yet",
    chapter: "",
    targetHref: href,
    handoffHref: request.key ? requestHref(request.key) : undefined,
  };
}

/** Those a wait is on come first, then members, then viewers. */
function faces(
  people: readonly Person[],
  waits: readonly OutlineRequest[],
): AvatarStackPerson[] {
  const addressed = new Set(waits.map(({ waits_on }) => waits_on?.id));
  const rank = ({ id, role }: Person) =>
    addressed.has(id) ? 0 : role === "viewer" ? 2 : 1;
  return [...people]
    .sort((a, b) => rank(a) - rank(b) || a.id.localeCompare(b.id))
    .map((person) => ({
      id: person.id,
      name: person.name,
      // One letter: a second one is clipped where the faces overlap.
      initials: initials(person.name).charAt(0).toUpperCase(),
      detail: people.some(
        (other) => other.id !== person.id && other.name === person.name,
      )
        ? person.username
        : undefined,
    }));
}

export function projectLiveScene({
  detail,
  index,
  open,
  people,
  reader,
  clock,
  liveHref,
  taskHref,
  chapterHref,
  childHref,
  knowledgeHref,
  requestHref,
  download,
  fileHref,
}: {
  detail: TaskDetail;
  index: Outline | null;
  open: OpenChapter;
  people: readonly Person[];
  reader: string;
  clock: TaskClock;
  liveHref: string;
  taskHref: string;
  chapterHref: (chapter: number) => string | undefined;
  childHref: (key: string) => string | undefined;
  knowledgeHref: string;
  requestHref: (key: string) => string | undefined;
  download: FileSource["download"];
  fileHref: FileSource["fileHref"];
}): TaskLiveScene {
  const task = liveTask(detail, index);
  const agent = task.agent_name ?? task.planner_agent_name ?? task.person;
  const chapters = sceneChapters(index, open, agent, clock, chapterHref);
  const waits = liveRequests(index);
  const terminal =
    task.state === "done" ||
    task.state === "failed" ||
    task.state === "canceled"
      ? task.state
      : undefined;
  const end = terminal && task.ended_at ? Date.parse(task.ended_at) : clock.now;
  const latest = index?.header?.latest_chapter;
  const latestAt = index?.chapters.find(({ number }) => number === latest)?.at;
  const steps = [...(index?.objects ?? []), ...(open.body?.objects ?? [])]
    .filter((row) => row.kind === "checkpoint")
    .sort((a, b) => b.chapter - a.chapter)[0]?.record.steps;
  const verdict = task.review === "unreviewed" ? undefined : task.verdicts[0];
  return {
    id: task.task_id,
    spaceId: task.space.id,
    key: task.key,
    title: task.title,
    href: taskHref,
    liveHref,
    status: status(task),
    agent,
    sponsor: task.person,
    viewer: task.person_id === reader ? task.person : "",
    goal: "Unfiled",
    goalHref: "",
    elapsed: task.started_at ? elapsed(task.started_at, end) : "",
    started: task.started_at ? moment(task.started_at, clock) : "",
    updated: `${age(task.last_activity_at, clock.now)} ago`,
    liveAge: age(latestAt ?? task.last_activity_at, clock.now),
    attempt: task.attempt,
    version: task.result_version || undefined,
    steps: steps ? { done: steps.done, total: steps.of } : undefined,
    tested: task.result
      ? projectTested(task.result.verified, agent, clock)
      : [],
    chapters,
    files: shelfFiles(
      index?.header?.files ?? [],
      [...(index?.objects ?? []), ...(open.body?.objects ?? [])],
      { task, clock, download, fileHref },
    ),
    requests: questions(task, waits, agent, clock),
    children: children(task, index, open, childHref),
    canSuggest: false,
    canReview: false,
    proposal: proposal(task, index, knowledgeHref, requestHref),
    terminal,
    reason:
      task.failure?.reason ??
      task.cancel_reason?.words ??
      task.state_reason ??
      undefined,
    verdict:
      verdict?.verdict === "accepted"
        ? "accepted"
        : verdict?.verdict === "declined"
          ? "declined"
          : verdict?.verdict === "changes_requested"
            ? "returned"
            : undefined,
    verdictReason: verdict?.reason ?? undefined,
    verdictBy: verdict?.by.name,
    verdictWhen: verdict && moment(verdict.at, clock),
    presence: faces(people, waits),
    beforeFirst: chapters.length <= 1,
  };
}

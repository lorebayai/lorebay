import { agentNameForReader } from "@lorebay/ui/agent-name";
import type { Translate } from "@lorebay/ui/messages";
import type {
  TaskCheckpoint,
  TaskDetail,
  TaskFile,
  TaskRequestDetail,
  TaskResult,
  TaskResultVersion,
  TaskSummary,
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
  Ask,
  Fact,
  Scene,
  TaskActor,
  Tested,
} from "../../views/spaces/tasks/task-page/model";
import type { TaskPageViewProps } from "../../views/spaces/tasks/task-page/task-page-view";
import type { AnswerRecord } from "../../views/spaces/tasks/task-page/use-task";
import type { NowContent } from "../../views/spaces/tasks/task-page/views";
import {
  longAge,
  stylesFor,
} from "../../views/spaces/tasks/tasks-list/task-appearance";
import { duplicateStoredFileNames, spaceFileTargetPath } from "./files-data";
import {
  latestAgent,
  mergeEarlierVerdicts,
  projectCompletedReview,
  RETURN_TAG_LABELS,
} from "./task-review";
import { quietWords } from "./tasks-data";

type WaitingRequest = TaskDetail["waiting_requests"][number];

/** The reader's role in the task's space. */
export interface TaskSpaceAccess {
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
}

/** When the page was read, and the locale and zone it draws dates in. */
export interface TaskClock {
  locale: string;
  now: number;
  timeZone: string;
}

/** A clock with the words a projection writes ages in. */
export type TaskReading = TaskClock & { t: Translate };

/** Compares person IDs: two people can share a name. */
export function isTaskSponsor(task: TaskDetail, reader: string | undefined) {
  return reader !== undefined && task.person_id === reader;
}

export function canActInSpace({ role }: TaskSpaceAccess) {
  return Boolean(role) && role !== "viewer";
}

function isAbandoned({ state, flags }: TaskDetail) {
  return flags.some(({ kind }) =>
    state === "working"
      ? kind === "quiet" || kind === "claim_lapsed"
      : (state === "waiting" && kind === "agent_silent") ||
        (state === "planned" && kind === "not_started"),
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
export function taskAgent(task: TaskSummary, t?: Translate, reader?: string) {
  if (task.state === "planned" && task.planner_agent_name !== null) {
    const raw = task.planner_agent_name;
    const sponsor =
      task.planner_agent_sponsor ??
      (task.planner ? { name: task.planner } : undefined);
    const name = t
      ? agentNameForReader(t, raw, sponsor, reader ? { id: reader } : undefined)
      : raw;
    return {
      id: task.planner_agent_id,
      name,
      bare: raw,
      harness: task.planner_agent_vendor?.name,
    };
  }
  return latestAgent(task, t, reader);
}

function stateActor(task: TaskDetail, t?: Translate, reader?: string) {
  if (task.state_changed_agent_name === null)
    return { name: task.state_changed_by, harness: undefined };
  const sponsor =
    task.state_changed_agent_sponsor ??
    (task.state_changed_by ? { id: task.state_changed_by } : undefined);
  const name = t
    ? agentNameForReader(
        t,
        task.state_changed_agent_name,
        sponsor,
        reader ? { id: reader } : undefined,
      )
    : task.state_changed_agent_name;
  return {
    name,
    harness: task.state_changed_agent_vendor?.name,
  };
}

export function age(at: string, { t, now }: TaskReading) {
  const minutes = Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  return longAge(ageText(t, minutes)) ?? "";
}

function day(at: string, { locale, now, timeZone }: TaskClock) {
  return noticeDate(locale, at, timeZone, now);
}

function requestKind(kind: string) {
  const words = kind.replaceAll("_", " ");
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function waitingLabel(
  request: WaitingRequest,
  reader: string | undefined,
  clock: TaskReading,
) {
  const waitsOnYou = Boolean(reader && request.waits_on?.id === reader);
  const person = request.waits_on?.name;
  const firstName = person?.split(" ")[0] ?? person;
  return {
    waitsOnYou,
    recipient: waitsOnYou ? "you" : (firstName ?? "Not assigned yet"),
    who: person,
    key: request.key,
    kind: requestKind(request.kind),
    age: age(request.asked_at, clock),
  };
}

function waitFact(
  request: WaitingRequest,
  reader: string | undefined,
  clock: TaskReading,
  href?: string,
): Fact {
  const hold = waitingLabel(request, reader, clock);
  return {
    id: `wait-${request.id}`,
    label: "Waiting on",
    value: hold.recipient,
    sub: [hold.key, hold.kind, `Asked ${hold.age} ago`].join(" · "),
    keepSub: true,
    who: hold.who,
    ...(href ? { href } : {}),
  };
}

export function oldestWaitingRequest(requests: readonly WaitingRequest[]) {
  return requests.reduce<WaitingRequest | undefined>(
    (first, request) =>
      first && Date.parse(first.asked_at) <= Date.parse(request.asked_at)
        ? first
        : request,
    undefined,
  );
}

function selectedWaitingRequest(task: TaskDetail, primaryRequestId?: string) {
  return (
    (primaryRequestId
      ? task.waiting_requests.find(({ id }) => id === primaryRequestId)
      : undefined) ?? oldestWaitingRequest(task.waiting_requests)
  );
}

function extraWaitingRequests(task: TaskDetail, primaryRequestId?: string) {
  if (task.state !== "waiting") return [];
  const selected = selectedWaitingRequest(task, primaryRequestId);
  return task.waiting_requests.length > 1 && selected
    ? task.waiting_requests.filter(({ id }) => id !== selected.id)
    : [];
}

function taskFacts(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskReading,
  requestHref?: (key: string) => string | undefined,
  primaryRequestId?: string,
): Fact[] {
  const { name: agent, harness } = taskAgent(task, clock.t, reader);
  const extraWaits = extraWaitingRequests(task, primaryRequestId);
  return [
    ...(agent
      ? [{ id: "agent", label: "Agent", value: agent, who: agent, harness }]
      : []),
    ...extraWaits.map((request) =>
      waitFact(request, reader, clock, requestHref?.(request.key)),
    ),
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
  clock: TaskReading,
  primaryRequestId?: string,
): Status {
  const selected = selectedWaitingRequest(task, primaryRequestId);
  const status = {
    kind: "now",
    tone: "wait",
    word: stylesFor.waiting.word,
  } as const;
  if (!selected)
    return {
      ...status,
      why: `Updated ${age(task.last_activity_at, clock)} ago`,
    };
  const hold = waitingLabel(selected, reader, clock);
  const more = extraWaitingRequests(task, selected.id).length;
  const why = [
    hold.key,
    hold.kind,
    !hold.who && hold.recipient,
    `Asked ${hold.age} ago`,
    more > 0 &&
      `${String(more)} more ${more === 1 ? "request" : "requests"} waiting`,
  ]
    .filter(Boolean)
    .join(" · ");
  if (!hold.who) return { ...status, why };
  return {
    ...status,
    word: `Waiting on ${hold.recipient}`,
    face: hold.waitsOnYou ? undefined : hold.who,
    why,
  };
}

function taskStatus(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskReading,
  primaryRequestId?: string,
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
    case "working": {
      const quiet = quietWords(task);
      return {
        kind: "now",
        tone: quiet ? "quiet" : "live",
        word: stylesFor.working.word,
        why: quiet ?? `Updated ${age(task.last_activity_at, clock)} ago`,
      };
    }
    case "waiting":
      return waitingStatus(task, reader, clock, primaryRequestId);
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

const emptyDuplicates: ReadonlySet<string> = new Set();

export interface TaskFileOptions {
  duplicateNames?: ReadonlySet<string>;
  fileHref?: (name: string, version?: number) => string | undefined;
  fileThumbnail?: (file: {
    id: string;
    key: string;
    file_name: string;
    version?: number;
  }) => string | undefined;
  downloadUrl?: (fileId: string, version?: number) => FileRecord["download"];
}

export function taskFile(
  file: TaskFile,
  task: TaskDetail,
  {
    duplicateNames,
    fileHref,
    fileThumbnail,
    downloadUrl,
  }: TaskFileOptions = {},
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
  const targetPath = spaceFileTargetPath(
    { key: file.key, name: `${task.key}/${file.file_name}` },
    duplicateNames ?? emptyDuplicates,
  );
  const kind = fileNameKind(file.file_name);
  return {
    ...record,
    title: file.file_name,
    filename: file.file_name,
    href: fileHref?.(targetPath, file.version),
    thumbnail: kind === "image" ? fileThumbnail?.(file) : undefined,
    kind,
    group: file.role === "requested" ? "review" : "support",
    size: file.size,
    version: file.version,
    summary: file.summary,
    extracted: file.scanned,
    download: downloadUrl?.(file.id, file.version),
  };
}

function taskChapter(
  checkpoint: TaskCheckpoint,
  { locale, timeZone, now, t }: TaskReading,
  reader?: string,
): HistoryChapter {
  const clock = new Intl.DateTimeFormat("en-US", {
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
    timeZone,
  }).format(new Date(checkpoint.at));
  const author = agentNameForReader(
    t,
    checkpoint.agent.name,
    checkpoint.agent_sponsor,
    reader ? { id: reader } : undefined,
  );
  return {
    number: checkpoint.chapter,
    headline: checkpoint.headline,
    when: `${noticeDate(locale, checkpoint.at, timeZone, now)}, ${clock}`,
    dateTime: checkpoint.at,
    author,
    harness: checkpoint.agent_vendor?.name,
    body: checkpoint.body ?? undefined,
    steps: checkpoint.steps ?? undefined,
  };
}

/** The server's latest checkpoint has no agent or steps; only a loaded checkpoint does. */
function latestCheckpoint(
  { latest_checkpoint: latest }: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
  t: Translate,
  reader?: string,
): Pick<NowContent, "headline" | "headlineBy" | "headlineByHarness" | "steps"> {
  if (!latest) return {};
  const loaded = checkpoints.find(({ at }) => at === latest.at);
  return {
    headline: latest.headline,
    headlineBy: loaded
      ? agentNameForReader(
          t,
          loaded.agent.name,
          loaded.agent_sponsor,
          reader ? { id: reader } : undefined,
        )
      : null,
    headlineByHarness: loaded?.agent_vendor?.name,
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

/** A note in the agent's words, then what to do if it comes to pass, as two sentences. */
function openNoteText({
  text,
  if_happens,
}: TaskResult["open"][number]): string {
  if (!if_happens) return text;
  const words = text.trimEnd();
  const stop = /[.!?…。！？]["'”’)\]]*$/u.test(words) ? "" : ".";
  return `${words}${stop} If that happens: ${if_happens}`;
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
    const notes = result.open.map((note) => `- ${openNoteText(note)}`);
    sections.push(`## Open\n\n${notes.join("\n")}`);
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

/** A finished result's words, without what its page shows elsewhere. */
function deliveredText(
  result: TaskResult,
  tabs: ReadonlySet<string>,
  placedNotes?: ReadonlySet<number>,
) {
  return resultText({
    ...result,
    headline: null,
    confidence: null,
    deliverables: result.deliverables.filter(
      (item) =>
        ("link" in item && Boolean(item.link)) ||
        (item.role !== "requested" && !("id" in item && tabs.has(item.id))),
    ),
    open: result.open.filter((_, index) => !placedNotes?.has(index)),
  });
}

/** Where a task's linked records live; a record with no address is drawn without one. */
export interface TaskLinkHrefs {
  task: (key: string) => string | undefined;
  knowledge: (path: string) => string | undefined;
}

function blockedStatus({ flags }: TaskDetail) {
  const [first, ...rest] = flags.filter(
    ({ kind }) => kind === "blocked" || kind === "upstream_canceled",
  );
  if (!first) return undefined;
  return rest.length > 0
    ? `${first.words} and ${String(rest.length)} more`
    : first.words;
}

function linkAgent(
  link: TaskDetail["blocked_by"][number],
  t?: Translate,
  reader?: string,
) {
  if (!link.agent_name) return undefined;
  return t
    ? agentNameForReader(
        t,
        link.agent_name,
        link.agent_sponsor,
        reader ? { id: reader } : undefined,
      )
    : link.agent_name;
}

function taskReference(
  link: TaskDetail["blocked_by"][number],
  hrefs: TaskLinkHrefs | undefined,
  t?: Translate,
  reader?: string,
) {
  return {
    label: link.title,
    href: hrefs?.task(link.key) ?? "",
    agent: linkAgent(link, t, reader),
    harness: link.agent_vendor?.name,
    state: stylesFor[link.state].word,
  };
}

/** The page's Sub-tasks section, absent while the task has none. */
function subtaskContent(
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
  t?: Translate,
  reader?: string,
) {
  if (!task.subtasks) return undefined;
  return {
    items: task.subtasks.map((link) => taskReference(link, hrefs, t, reader)),
    more: task.more_subtasks,
  };
}

function subtaskAgents(
  task: TaskDetail,
  t?: Translate,
  reader?: string,
): [string, string][] {
  return (task.subtasks ?? []).flatMap((link) => {
    if (!link.agent_name) return [];
    const display = linkAgent(link, t, reader) ?? link.agent_name;
    return [[display, link.agent_name]];
  });
}

function parentFacts(
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
): Fact[] {
  if (!task.parent) return [];
  const { key } = task.parent;
  return [
    { id: "parent", label: "Part of", value: key, href: hrefs?.task(key) },
  ];
}

function plannedContent(
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
  t?: Translate,
  reader?: string,
) {
  const references = (links: TaskDetail["blocked_by"]) =>
    links.map((link) => ({
      ...taskReference(link, hrefs, t, reader),
      agent: linkAgent(link, t, reader) ?? "Agent",
    }));
  return {
    brief: task.brief ?? undefined,
    status: blockedStatus(task),
    blockedBy: references(task.blocked_by),
    blocks: references(task.blocks),
    knowledge: task.knowledge.map(({ path, removed }) => ({
      label: path,
      href: hrefs?.knowledge(path) ?? "",
      removed,
    })),
  };
}

function taskContent(
  task: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
  {
    result,
    hrefs,
    clock,
    reader,
  }: {
    result?: string;
    hrefs?: TaskLinkHrefs;
    clock: TaskReading;
    reader?: string;
  },
): TaskPageViewProps["content"] {
  const actor = stateActor(task, clock.t, reader);
  switch (task.state) {
    case "planned":
      return { planned: plannedContent(task, hrefs, clock.t, reader) };
    case "working":
    case "waiting":
      return {
        now: {
          ...latestCheckpoint(task, checkpoints, clock.t, reader),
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
      return { delivered: {} };
    case "failed":
      return {
        failed: {
          failure: task.failure?.reason ?? task.state_reason ?? undefined,
          failureBy: task.failure?.source === "rule" ? null : actor.name,
          failureByHarness: actor.harness,
          tried: task.failure?.tried ?? undefined,
          needs: task.failure?.needs ?? undefined,
          next: task.failure?.next ?? undefined,
          result,
        },
      };
    case "canceled":
      return {
        canceled: {
          actor: actor.name,
          actorHarness: actor.harness,
          // An agent's cancel keeps its words apart; its state reason is the server's phrase.
          why: task.cancel_reason?.words ?? task.state_reason ?? undefined,
          sideEffect: task.side_effects ?? undefined,
          result,
        },
      };
  }
}

function decisionVersion(
  request: TaskRequestDetail,
  operations: readonly string[],
) {
  const version = request.decisions.find(({ operation }) =>
    operations.includes(operation),
  )?.bound.version;
  return typeof version === "number" ? version : undefined;
}

export function requester(
  {
    asker,
    requester_agent_name: name,
    requested_by,
  }: Pick<TaskRequestDetail, "asker" | "requester_agent_name" | "requested_by">,
  agent: { name: string; harness?: string },
  t?: Translate,
  reader?: string,
): { name: string; harness?: string } {
  if (asker?.kind === "person") return { name: asker.name ?? "Former member" };
  if (!name) return agent;
  const sponsor =
    asker?.kind === "agent"
      ? { id: asker.sponsor, name: requested_by }
      : undefined;
  return {
    name: t
      ? agentNameForReader(
          t,
          name,
          sponsor,
          reader ? { id: reader } : undefined,
        )
      : name,
    harness: asker?.vendor?.name,
  };
}

function waitingAsk(
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskReading,
  request: TaskRequestDetail | undefined,
  requestHref?: (key: string) => string | undefined,
): Ask | undefined {
  if (task.state !== "waiting" || !request || !request.words) return undefined;
  const waitingItem = task.waiting_requests.find(({ id }) => id === request.id);
  if (!waitingItem) return undefined;
  const isReader = Boolean(reader && request.waits_on?.id === reader);
  const { words } = request;
  const agent = taskAgent(task, clock.t, reader);
  const { name: who, harness } = requester(
    request,
    {
      name: agent.name ?? task.person,
      harness: agent.harness,
    },
    clock.t,
    reader,
  );
  const askedAge = age(waitingItem.asked_at, clock);
  const answerer = request.waits_on?.name ?? undefined;
  const requestLink =
    waitingItem.key && requestHref
      ? {
          requestKey: waitingItem.key,
          requestHref: requestHref(waitingItem.key),
        }
      : undefined;
  if ("question" in words) {
    const version = isReader
      ? decisionVersion(request, ["answer_request"])
      : undefined;
    return {
      taskId: task.task_id,
      spaceId: task.space.id,
      id: request.id,
      kind: "answer",
      version,
      forReader: isReader,
      canDecide: isReader && version !== undefined,
      who,
      harness,
      verb: "asked",
      age: askedAge,
      ...requestLink,
      title: words.question,
      short: words.question,
      act: "Answer",
      options: words.options,
      answerer,
      meanwhile: words.meanwhile,
      fallback: words.if_no_answer?.text,
    };
  }
  if ("action" in words) {
    const version = isReader
      ? decisionVersion(request, ["approve_request", "decline_request"])
      : undefined;
    return {
      taskId: task.task_id,
      spaceId: task.space.id,
      id: request.id,
      kind: "approval",
      version,
      forReader: isReader,
      canDecide: isReader && version !== undefined,
      who,
      harness,
      verb: "asked for approval",
      age: askedAge,
      ...requestLink,
      title: words.action,
      short: words.action,
      act: "Approve",
      answerer,
      meanwhile: words.meanwhile,
      approval: {
        decisions: isReader ? request.decisions : [],
        values: words.values,
        preview: words.preview?.filter(
          (item): item is string => typeof item === "string",
        ),
        goal: "",
        goalHref: "",
        gate: words.gate,
      },
    };
  }
  return undefined;
}

function failedRetryAsk(
  task: TaskDetail,
  isSponsor: boolean,
  clock: TaskReading,
  taskHref?: string,
  reader?: string,
): Ask | undefined {
  if (task.state !== "failed" || !isSponsor) return undefined;
  const { name: agent, harness } = taskAgent(task, clock.t, reader);
  const target = taskHref ? `${task.key}: ${taskHref}` : task.key;
  const nextStep = task.failure?.next?.trim();
  const needs = task.failure?.needs?.trim();
  const prompt = [
    `Start a new task linked to ${target}.`,
    nextStep && `Last next step: ${nextStep}.`,
    needs && `It needs: ${needs}.`,
  ]
    .filter(Boolean)
    .join(" ");
  return {
    taskId: task.task_id,
    spaceId: task.space.id,
    id: "retry",
    kind: "prompt",
    who: agent ?? task.person,
    harness,
    verb: "stopped",
    age: age(task.ended_at ?? task.state_changed_at, clock),
    title: agent
      ? `Start a new task with ${agent}`
      : "Start a new task to retry",
    short: agent ? `Retry with ${agent}` : "Retry task",
    act: "Retry",
    prompt: {
      button: "Copy a prompt to retry",
      text: prompt,
      hint: "Paste it in your agent chat.",
    },
  };
}

export interface InitialHold {
  answer: AnswerRecord;
  holdKey: string;
  remainingMs: number;
}

export function waitingHoldEntry(
  task: TaskDetail,
  request: TaskRequestDetail | undefined,
  clock: TaskClock,
): InitialHold | null {
  const answer = waitingHoldAnswer(task, request, clock);
  if (!answer || !request?.hold || request.hold.kind !== "pick") return null;
  if (request.hold.state !== "held") return null;
  const remainingMs = Math.max(
    0,
    Date.parse(request.hold.deadline) - Date.parse(request.hold.server_time),
  );
  return {
    answer,
    remainingMs,
    holdKey: `${answer.id}:${String(answer.requestVersion ?? "")}:${request.hold.option.id}:${request.hold.deadline}`,
  };
}

export function waitingHoldAnswer(
  task: TaskDetail,
  request: TaskRequestDetail | undefined,
  clock: TaskClock,
): AnswerRecord | null {
  if (!request?.hold || request.hold.kind !== "pick") return null;
  if (request.hold.state !== "held") return null;
  const remaining = Math.max(
    0,
    Date.parse(request.hold.deadline) - Date.parse(request.hold.server_time),
  );
  return {
    id: request.id,
    taskId: task.task_id,
    spaceId: task.space.id,
    requestVersion: decisionVersion(request, ["answer_request"]),
    optionId: request.hold.option.id,
    words: request.hold.option.label,
    date: day(request.hold.server_time, clock),
    due: clock.now + remaining,
    channel: "on the web",
  };
}

/** A task as its page draws it, from the server's answers alone. */
export function projectTask(
  task: TaskDetail,
  {
    reader,
    space,
    writable,
    clock,
    checkpoints,
    result,
    selectedRow,
    historyRows = [],
    fileHref,
    fileThumbnail,
    waitingRequest,
    taskHref,
    requestHref,
    linkHrefs,
    downloadUrl,
    placedNotes,
    documents = [],
    files = task.files,
  }: {
    /** The reader's person ID, when the server gives it. */
    reader: string | undefined;
    space: TaskSpaceAccess;
    writable: boolean;
    clock: TaskReading;
    checkpoints: readonly TaskCheckpoint[];
    /** The result of the version on screen, or null before the first write. */
    result: TaskResult | null;
    /** Saved version selected from history or during rework, when not current. */
    selectedRow?: TaskResultVersion;
    historyRows?: readonly TaskResultVersion[];
    waitingRequest?: TaskRequestDetail;
    taskHref?: string;
    requestHref?: (key: string) => string | undefined;
    linkHrefs?: TaskLinkHrefs;
    placedNotes?: ReadonlySet<number>;
    /** The files the reader opens in tabs of their own. */
    documents?: readonly { id: string }[];
    files?: readonly TaskFile[];
  } & TaskFileOptions,
) {
  const isSponsor = isTaskSponsor(task, reader);
  const completed = selectedRow !== undefined || task.state === "done";
  const duplicateNames = duplicateStoredFileNames(
    files.map((file) =>
      "link" in file
        ? { name: "", link: file.link }
        : { name: `${task.key}/${file.file_name}` },
    ),
  );
  const fileOptions: TaskFileOptions = {
    duplicateNames,
    fileHref,
    fileThumbnail,
    downloadUrl,
  };

  if (completed) {
    const review = projectCompletedReview(task, {
      selected: selectedRow,
      reader,
      space,
      writable,
      isSponsor,
      clock,
      taskHref,
    });
    const completedResult = result;
    const earlierVerdicts = mergeEarlierVerdicts(
      task,
      selectedRow,
      historyRows,
      review.standing?.id,
      clock,
    );
    const verifiedAgents: [string, string][] =
      completedResult?.verified.flatMap((item) =>
        item.outcomes
          .filter((outcome) => outcome.by.kind === "agent")
          .map((outcome): [string, string] => [
            agentNameForReader(
              clock.t,
              outcome.by.name,
              outcome.by.sponsor,
              reader ? { id: reader } : undefined,
            ),
            outcome.by.name,
          ]),
      ) ?? [];
    const bareMaker = selectedRow
      ? selectedRow.agent_name
      : (latestAgent(task).bare ?? task.person);
    const plannerPair: [string, string][] =
      !selectedRow && task.planner_agent_name
        ? [
            [
              agentNameForReader(
                clock.t,
                task.planner_agent_name,
                task.planner_agent_sponsor ??
                  (task.planner ? { name: task.planner } : undefined),
                reader ? { id: reader } : undefined,
              ),
              task.planner_agent_name,
            ],
          ]
        : [];
    const changerPair: [string, string][] =
      !selectedRow && task.state_changed_agent_name
        ? [
            [
              stateActor(task, clock.t, reader).name ??
                task.state_changed_agent_name,
              task.state_changed_agent_name,
            ],
          ]
        : [];
    const checkpointPairs: [string, string][] = checkpoints.map(
      (checkpoint) => [
        agentNameForReader(
          clock.t,
          checkpoint.agent.name,
          checkpoint.agent_sponsor,
          reader ? { id: reader } : undefined,
        ),
        checkpoint.agent.name,
      ],
    );
    const agents: [string, string][] = [
      [review.maker, bareMaker],
      ...plannerPair,
      ...changerPair,
      ...checkpointPairs,
      ...verifiedAgents,
      ...subtaskAgents(task, clock.t, reader),
    ];
    const actors: Record<string, TaskActor> = Object.fromEntries(
      agents.map(([display, bare]) => [
        display,
        { agent: true, initials: Array.from(bare.trim())[0] },
      ]),
    );
    const facts: Fact[] = [
      {
        id: "agent",
        label: "Agent",
        value: review.maker,
        who: review.maker,
        harness: review.makerHarness,
      },
      ...(!selectedRow && task.review_request
        ? [waitFact(task.review_request, reader, clock)]
        : []),
      ...parentFacts(task, linkHrefs),
    ];
    const scene: Scene = {
      id: task.task_id,
      spaceId: task.space.id,
      key: task.key,
      title: task.title,
      space: task.space.slug,
      viewer: isSponsor ? task.person : "",
      sponsor: task.person,
      agent: review.maker,
      harness: review.makerHarness,
      status:
        review.status.word === "Accepted"
          ? "accepted"
          : review.status.word === "Returned"
            ? "returned"
            : review.status.word === "Declined"
              ? "declined"
              : review.status.word === "To review"
                ? "to review"
                : "delivered",
      ...review.status,
      facts,
      headline: completedResult?.headline?.trim() || undefined,
      ask: review.ask,
      comments: 0,
    };
    const resultFiles = completedResult
      ? deliverableFiles(completedResult.deliverables, task, fileOptions)
      : [];
    // A result waiting for review opens on its file, not on a summary.
    const opensOnFile =
      review.ask?.kind === "verdict" &&
      (documents.length > 0 ||
        resultFiles.some(({ group }) => group === "review"));
    const historyLocations = projectHistoryLocations(
      completedResult,
      checkpoints,
    );
    return {
      scene,
      isSponsor,
      canAccept: review.canAccept,
      canDecideResult: review.canDecideResult,
      canAnswer: review.canAnswer,
      acceptanceAuthority: review.acceptanceAuthority,
      waitingOnReviewer: review.waitingOnReviewer,
      liveResult: review.liveResult,
      nameVerdictVersion: review.liveResult !== undefined,
      actors,
      verdictReason: review.verdictReason,
      earlierVerdicts,
      returnReason: undefined,
      returnTag: undefined,
      content: {
        delivered:
          completedResult && !opensOnFile
            ? {
                markdown: deliveredText(
                  completedResult,
                  new Set(documents.map(({ id }) => id)),
                  placedNotes,
                ),
              }
            : {},
        subtasks: subtaskContent(task, linkHrefs, clock.t, reader),
        history: checkpoints.map((checkpoint) =>
          taskChapter(checkpoint, clock, reader),
        ),
      },
      files: resultFiles,
      tested: completedResult
        ? projectTested(
            completedResult.verified,
            review.maker,
            clock,
            review.makerHarness,
            reader,
          )
        : [],
      verifiedCount: completedResult?.verified_count,
      confidence: completedResult?.confidence
        ? {
            level: confidenceLabel(completedResult.confidence.level),
            words: completedResult.confidence.reason,
          }
        : undefined,
      details: projectDetails(completedResult, placedNotes),
      historyLocations,
      taskRecord: selectedRow
        ? {
            attempt: review.attempt,
            ended: day(selectedRow.created_at, clock),
          }
        : {
            attempt: review.attempt,
            created: day(task.created_at, clock),
            started: task.started_at ? day(task.started_at, clock) : undefined,
            ended: task.ended_at ? day(task.ended_at, clock) : undefined,
          },
    };
  }

  const { name, bare: bareAgent, harness } = taskAgent(task, clock.t, reader);
  const agent = name ?? task.person;
  const ask =
    waitingAsk(task, reader, clock, waitingRequest, requestHref) ??
    failedRetryAsk(task, isSponsor, clock, taskHref, reader);
  const scene: Scene = {
    id: task.task_id,
    spaceId: task.space.id,
    key: task.key,
    title: task.title,
    space: task.space.slug,
    // Keep viewer strictly for the sponsor so namesakes do not resolve as "you".
    viewer: isSponsor ? task.person : "",
    sponsor: task.person,
    agent,
    harness,
    status: task.state,
    ...taskStatus(task, reader, clock, waitingRequest?.id),
    facts: [
      ...taskFacts(task, reader, clock, requestHref, waitingRequest?.id),
      ...parentFacts(task, linkHrefs),
    ],
    headline: result?.headline ?? undefined,
    ask,
    claimLapsed: task.flags.some(({ kind }) => kind === "claim_lapsed"),
    comments: 0,
  };
  const agentEntries: [string, string][] = [
    ...(task.agent_name
      ? [
          [
            agentNameForReader(
              clock.t,
              task.agent_name,
              task.agent_sponsor ?? { id: task.person_id, name: task.person },
              reader ? { id: reader } : undefined,
            ),
            task.agent_name,
          ] as [string, string],
        ]
      : []),
    ...(task.planner_agent_name
      ? [
          [
            agentNameForReader(
              clock.t,
              task.planner_agent_name,
              task.planner_agent_sponsor ??
                (task.planner ? { name: task.planner } : undefined),
              reader ? { id: reader } : undefined,
            ),
            task.planner_agent_name,
          ] as [string, string],
        ]
      : []),
    ...(task.state_changed_agent_name
      ? [
          [
            stateActor(task, clock.t, reader).name ??
              task.state_changed_agent_name,
            task.state_changed_agent_name,
          ] as [string, string],
        ]
      : []),
    ...(bareAgent ? [[agent, bareAgent] as [string, string]] : []),
    ...checkpoints.map(
      (checkpoint): [string, string] => [
        agentNameForReader(
          clock.t,
          checkpoint.agent.name,
          checkpoint.agent_sponsor,
          reader ? { id: reader } : undefined,
        ),
        checkpoint.agent.name,
      ],
    ),
    ...subtaskAgents(task, clock.t, reader),
  ];
  const actors: Record<string, TaskActor> = Object.fromEntries(
    agentEntries.map(([display, bare]) => [
      display,
      { agent: true, initials: Array.from(bare.trim())[0] },
    ]),
  );
  const activeRework = task.state === "working" || task.state === "waiting";
  return {
    scene,
    isSponsor,
    canAccept: false,
    canDecideResult: false,
    canAnswer: canActInSpace(space),
    acceptanceAuthority: undefined,
    waitingOnReviewer: undefined,
    liveResult: undefined,
    nameVerdictVersion: undefined,
    actors,
    verdictReason: undefined,
    earlierVerdicts: mergeEarlierVerdicts(
      task,
      undefined,
      historyRows,
      undefined,
      clock,
    ),
    returnReason: activeRework ? (task.return_reason ?? undefined) : undefined,
    returnTag:
      activeRework && task.return_tag
        ? RETURN_TAG_LABELS[task.return_tag]
        : undefined,
    content: {
      ...taskContent(task, checkpoints, {
        result: resultText(result),
        hrefs: linkHrefs,
        clock,
        reader,
      }),
      subtasks: subtaskContent(task, linkHrefs, clock.t, reader),
      history: checkpoints.map((checkpoint) =>
        taskChapter(checkpoint, clock, reader),
      ),
    },
    files: files.map((file) => taskFile(file, task, fileOptions)),
    tested: [] as readonly Tested[],
    verifiedCount: undefined,
    confidence: undefined,
    details: undefined,
    historyLocations: undefined,
    taskRecord: {
      attempt: task.attempt,
      created: day(task.created_at, clock),
      started: task.started_at ? day(task.started_at, clock) : undefined,
      ended: task.ended_at ? day(task.ended_at, clock) : undefined,
    },
  };
}

const CONFIDENCE_LABELS = {
  high: "High confidence",
  medium: "Medium confidence",
  low: "Low confidence",
} as const;

function confidenceLabel(level: "high" | "medium" | "low") {
  return CONFIDENCE_LABELS[level];
}

function projectDetails(
  result: TaskResult | null,
  placedNotes?: ReadonlySet<number>,
) {
  if (!result) {
    return { next: "", decisions: [], deadEnds: [], notes: [] };
  }
  return {
    next: result.next?.trim() ?? "",
    decisions: result.decisions.map(formatDecisionDetail),
    deadEnds: result.decisions
      .map((decision) => decision.dead_ends?.trim() ?? "")
      .filter(Boolean),
    notes: result.open
      .filter((_, index) => !placedNotes?.has(index))
      .map(openNoteText),
  };
}

function formatDecisionDetail(
  decision: TaskResult["decisions"][number],
): string {
  const parts = [decision.choice];
  if (decision.reason) parts[0] = `${decision.choice} — ${decision.reason}`;
  if (decision.alternatives_ruled_out) {
    parts.push(`ruled out: ${decision.alternatives_ruled_out}`);
  }
  return parts.join("; ");
}

function projectHistoryLocations(
  result: TaskResult | null,
  checkpoints: readonly TaskCheckpoint[],
): Record<string, number> | undefined {
  if (!result || checkpoints.length === 0) return undefined;
  const chapters = new Map(
    checkpoints.map((checkpoint) => [checkpoint.id, checkpoint.chapter]),
  );
  const locations: Record<string, number> = {};
  for (const item of result.verified) {
    if (!item.checkpoint) continue;
    const chapter = chapters.get(item.checkpoint);
    if (chapter !== undefined) locations[item.key] = chapter;
  }
  result.decisions.forEach((decision, index) => {
    if (!("checkpoint" in decision) || !decision.checkpoint) return;
    const chapter = chapters.get(decision.checkpoint);
    if (chapter !== undefined) locations[`decision-${String(index)}`] = chapter;
  });
  return Object.keys(locations).length > 0 ? locations : undefined;
}

export function deliverableFiles(
  deliverables: TaskResult["deliverables"],
  task: TaskDetail,
  options: TaskFileOptions = {},
): FileRecord[] {
  return deliverables.map((item) => {
    if ("tombstone" in item) {
      const link = item.role === "link";
      return {
        id: item.key,
        spaceId: task.space.id,
        taskId: task.task_id,
        title: link ? item.name.replace(/^https?:[/\\]*/iu, "") : item.name,
        filename: link ? undefined : item.name,
        kind: link ? "link" : fileNameKind(item.name),
        group:
          item.role === "requested"
            ? "review"
            : item.role === "link"
              ? "links"
              : "support",
        summary: item.tombstone,
        preview: "none",
        tombstone: item.tombstone,
      };
    }
    if ("link" in item && item.link) {
      const { address, title } = item.link;
      return {
        id: item.id,
        spaceId: task.space.id,
        taskId: task.task_id,
        title: title ?? address.replace(/^https?:[/\\]*/iu, ""),
        kind: "link",
        group: "links",
        summary: item.summary ?? "",
        host: URL.parse(address)?.host,
        url: address,
      };
    }
    const kind = fileNameKind(item.title);
    const targetPath = spaceFileTargetPath(
      item,
      options.duplicateNames ?? emptyDuplicates,
    );
    return {
      id: item.id,
      spaceId: task.space.id,
      taskId: task.task_id,
      title: item.title,
      filename: item.title,
      href:
        item.version === undefined
          ? undefined
          : options.fileHref?.(targetPath, item.version),
      thumbnail:
        kind === "image" && item.version !== undefined
          ? options.fileThumbnail?.({
              id: item.id,
              key: item.key,
              file_name: item.title,
              version: item.version,
            })
          : undefined,
      kind,
      group: item.role === "requested" ? "review" : "support",
      size: item.size ?? undefined,
      version: item.version,
      summary: item.summary ?? "",
      extracted: item.scanned,
      download:
        item.version === undefined
          ? undefined
          : options.downloadUrl?.(item.id, item.version),
    };
  });
}

function decidingOutcome(item: TaskResult["verified"][number]) {
  switch (item.state) {
    case "failed":
      return item.outcomes.findLast((entry) => !entry.pass);
    case "checked":
      return item.outcomes.findLast((entry) => entry.independent && entry.pass);
    case "claimed_pass":
      return item.outcomes.findLast(
        (entry) => !entry.independent && entry.pass,
      );
    case "not_run":
      return undefined;
  }
}

export function projectTested(
  verified: TaskResult["verified"],
  fallbackAgent: string,
  clock: TaskReading,
  fallbackHarness?: string,
  reader?: string,
): Tested[] {
  const actorName = (
    by: TaskResult["verified"][number]["outcomes"][number]["by"],
  ) =>
    by.kind === "agent"
      ? agentNameForReader(
          clock.t,
          by.name,
          by.sponsor,
          reader ? { id: reader } : undefined,
        )
      : by.name;
  return verified.map((item) => {
    const outcome = decidingOutcome(item);
    const state =
      item.state === "checked"
        ? ("passed" as const)
        : item.state === "claimed_pass"
          ? ("claimed" as const)
          : item.state === "failed"
            ? ("failed" as const)
            : ("unchecked" as const);
    return {
      id: item.key,
      title: item.what,
      state,
      stateLine: item.state_line,
      claimedOutcome: item.outcome,
      claimedBy: item.outcome === "not_run" ? undefined : fallbackAgent,
      claimHarness: fallbackHarness,
      evidence: item.evidence ?? undefined,
      who:
        (outcome ? actorName(outcome.by) : undefined) ??
        (item.state === "not_run" ? undefined : fallbackAgent),
      harness: outcome ? outcome.by.vendor?.name : fallbackHarness,
      words: outcome?.note ?? undefined,
      when: outcome?.at ? day(outcome.at, clock) : undefined,
      outcomes: item.outcomes.map((entry) => ({
        id: entry.id,
        pass: entry.pass,
        by: {
          ...entry.by,
          name: actorName(entry.by),
          harness: entry.by.vendor?.name,
        },
        at: day(entry.at, clock),
        evidence: entry.evidence ?? undefined,
        note: entry.note ?? undefined,
        independent: entry.independent,
      })),
    };
  });
}

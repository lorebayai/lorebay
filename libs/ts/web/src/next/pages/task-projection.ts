import { personFirstName } from "@lorebay/ui/person-initials";
import type { WritesClosed } from "../../api/space-settings";
import { agentName } from "../../agent-name";
import { fileTombstoneText } from "@lorebay/ui/file-tombstone";
import type { FileThumbnailPreview } from "@lorebay/ui/file-thumbnail";
import { formatLinkReports } from "@lorebay/ui/link-report-format";
import type { Translate } from "@lorebay/ui/messages";
import { formats } from "@lorebay/ui/format";
import type {
  TaskCheckpoint,
  TaskDetail,
  TaskFile,
  TaskRequestDetail,
  TaskResult,
  TaskResultVersion,
} from "../../api/tasks";
import {
  fileNameKind,
  fileWarning,
  previewsAsImage,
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
import { taskStatusLabel } from "../../views/spaces/tasks/tasks-list/task-appearance";
import { ifNoAnswerBy } from "./inbox-projection";
import {
  projectEarlierVerdicts,
  projectCompletedReview,
  returnTagLabel,
} from "./task-review";
import { takenBackWords } from "./request-projection";
import {
  resolveTaskVerdicts,
  type ResolvedTaskVerdicts,
} from "./task-verdicts";
import {
  isQuietTask,
  quietWords,
  taskAgent,
  taskOwnerSponsor,
} from "./tasks-data";

export { taskAgent } from "./tasks-data";

type WaitingRequest = TaskDetail["waiting_requests"][number];

/** The reader's access in the task's space. */
export interface TaskSpaceAccess {
  closed?: WritesClosed;
  role?: "owner" | "admin" | "contributor" | "viewer" | null;
}

/** When the page was read, and the locale and zone it draws dates in. */
export interface TaskClock {
  locale: string;
  now: number;
  timeZone: string;
}

/** Compares person IDs: two people can share a name. */
export function isTaskSponsor(task: TaskDetail, reader: string | undefined) {
  return reader !== undefined && task.person_id === reader;
}

export function canActInSpace({ role, closed }: TaskSpaceAccess) {
  return !closed && Boolean(role) && role !== "viewer";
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

export function canFileTask(
  task: TaskDetail,
  reader: string | undefined,
  space: TaskSpaceAccess,
) {
  return (
    (task.state === "working" ||
      task.state === "waiting" ||
      task.state === "done") &&
    (space.role === "owner" ||
      space.role === "admin" ||
      (isTaskSponsor(task, reader) && canActInSpace(space)))
  );
}

function stateActor(
  t: Translate,
  task: TaskDetail,
  reader: string | undefined,
) {
  return task.state_changed_agent_name === null
    ? { name: task.state_changed_by, harness: undefined }
    : {
        name: agentName(
          t,
          task.state_changed_agent_name,
          task.state_changed_agent_sponsor,
          reader,
        ),
        harness: task.state_changed_agent_vendor?.name,
      };
}

export function age(at: string, { locale, now }: TaskClock) {
  const minutes = Math.max(0, Math.floor((now - Date.parse(at)) / 60_000));
  return formats(locale).age(minutes, "words");
}

function day(at: string, { locale, now, timeZone }: TaskClock) {
  return formats(locale, timeZone).date(at, now);
}

function lapsedSince(at: string, { locale, now, timeZone }: TaskClock) {
  const format = formats(locale, timeZone);
  const time = format.time(at);
  return format.isoDay(at) === format.isoDay(now)
    ? time
    : `${format.date(at, now)}, ${time}`;
}

function requestKind(t: Translate, kind: string) {
  return t("web.tasks.taskPage.requestKind", { kind });
}

function waitingLabel(
  t: Translate,
  request: WaitingRequest,
  reader: string | undefined,
  clock: TaskClock,
) {
  const waitsOnYou = Boolean(reader && request.waits_on?.id === reader);
  const person = request.waits_on?.name;
  const firstName = personFirstName(person ?? "") || undefined;
  return {
    waitsOnYou,
    recipient: waitsOnYou
      ? t("web.tasks.taskPage.you")
      : (firstName ?? t("web.tasks.taskPage.notAssignedYet")),
    who: person,
    key: request.key,
    kind: requestKind(t, request.kind),
    age: age(request.asked_at, clock),
  };
}

function waitFact(
  t: Translate,
  request: WaitingRequest,
  reader: string | undefined,
  clock: TaskClock,
  href?: string,
  taskFinished?: boolean,
): Fact {
  const hold = waitingLabel(t, request, reader, clock);
  const label = request.blocking
    ? t("web.tasks.taskPage.waitingOnLabel")
    : request.kind === "question"
      ? t("web.tasks.openQuestion")
      : t("web.tasks.openRequest");
  const detail = taskFinished
    ? t("web.tasks.taskFinished")
    : request.blocking
      ? hold.kind
      : t("web.tasks.doesNotBlockTask");
  const refParts = [hold.key, detail];
  const subParts = [t("web.tasks.taskPage.askedAgo", { age: hold.age })];
  return {
    id: `wait-${request.id}`,
    label,
    value: hold.recipient,
    refParts,
    subParts,
    sub: formats(clock.locale).list([...refParts, ...subParts], "dot"),
    keepSub: true,
    who: hold.who,
    ...(href ? { href } : {}),
  };
}

export function oldestWaitingRequest(requests: readonly WaitingRequest[]) {
  return requests.reduce<WaitingRequest | undefined>((first, request) => {
    if (!first) return request;
    if (first.blocking !== request.blocking)
      return request.blocking ? request : first;
    return Date.parse(first.asked_at) <= Date.parse(request.asked_at)
      ? first
      : request;
  }, undefined);
}

function selectedWaitingRequest(task: TaskDetail, primaryRequestId?: string) {
  return (
    (primaryRequestId
      ? task.waiting_requests.find(({ id }) => id === primaryRequestId)
      : undefined) ?? oldestWaitingRequest(task.waiting_requests)
  );
}

function extraWaitingRequests(task: TaskDetail, primaryRequestId?: string) {
  const selected = selectedWaitingRequest(task, primaryRequestId);
  return task.waiting_requests.length > 1 && selected
    ? task.waiting_requests.filter(({ id }) => id !== selected.id)
    : [];
}

function goalFacts(t: Translate, task: TaskDetail): Fact[] {
  return task.goal
    ? [
        {
          id: "goal",
          label: t("web.tasks.goalPicker.label"),
          value: `${task.goal.key} · ${task.goal.title}`,
        },
      ]
    : [];
}

function taskPageAgent(task: TaskDetail) {
  const agent = taskAgent(task);
  return { ...agent, sponsor: taskOwnerSponsor(task, agent.sponsor) };
}

function taskFacts(
  t: Translate,
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
  requestHref?: (key: string) => string | undefined,
  primaryRequestId?: string,
  offerFact?: Fact,
): Fact[] {
  const { name, harness, sponsor } = taskPageAgent(task);
  const agent = name && agentName(t, name, sponsor, reader);
  const primary = selectedWaitingRequest(task, primaryRequestId);
  const extraWaits = extraWaitingRequests(task, primaryRequestId);
  return [
    ...goalFacts(t, task),
    ...(agent
      ? [
          {
            id: "agent",
            label: t("web.tasks.taskPage.agentLabel"),
            value: agent,
            who: agent,
            harness,
          },
        ]
      : []),
    ...(offerFact ? [offerFact] : []),
    ...(primary &&
    requestHref?.(primary.key) &&
    (!offerFact || primary.id !== task.offer?.request_id)
      ? [waitFact(t, primary, reader, clock, requestHref(primary.key))]
      : []),
    ...extraWaits
      .filter(({ id }) => !offerFact || id !== task.offer?.request_id)
      .map((request) =>
        waitFact(t, request, reader, clock, requestHref?.(request.key)),
      ),
  ];
}

type Status = Pick<
  Scene,
  "kind" | "tone" | "word" | "why" | "settledAge" | "face" | "statusBy"
>;

/** A state with the person who set it when applicable, and the day. */
function settledStatus(
  t: Translate,
  task: TaskDetail,
  clock: TaskClock,
  kind: Scene["kind"],
  tone: Scene["tone"],
): Status {
  const word = taskStatusLabel(t, task.state);
  const person = task.state_changed_agent_name
    ? undefined
    : (task.state_changed_by ?? undefined);
  const on = day(task.state_changed_at, clock);
  return {
    kind,
    tone,
    word,
    why: person
      ? t("web.tasks.taskPage.settledByOn", {
          person,
          state: task.state,
          date: on,
        })
      : t("web.tasks.taskPage.settledOn", { state: task.state, date: on }),
    settledAge: age(task.ended_at ?? task.state_changed_at, clock),
    statusBy: person,
  };
}

function waitingStatus(
  t: Translate,
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
  primaryRequestId?: string,
): Status {
  const selected = selectedWaitingRequest(task, primaryRequestId);
  const status = {
    kind: "now",
    tone: "wait",
    word: taskStatusLabel(t, "waiting"),
  } as const;
  if (!selected)
    return {
      ...status,
      why: t("web.tasks.taskPage.updatedAgo", {
        age: age(task.last_activity_at, clock),
      }),
    };
  const hold = waitingLabel(t, selected, reader, clock);
  const more = extraWaitingRequests(task, selected.id).filter(
    ({ blocking }) => blocking,
  ).length;
  const why = formats(clock.locale).list(
    [
      hold.kind,
      !hold.who && hold.recipient,
      t("web.tasks.taskPage.askedAgo", { age: hold.age }),
      more > 0 && t("web.tasks.taskPage.moreRequestsWaiting", { count: more }),
    ].filter((part): part is string => Boolean(part)),
    "dot",
  );
  if (!hold.who) return { ...status, why };
  return {
    ...status,
    word: t("web.tasks.taskPage.waitingOnRecipient", {
      recipient: hold.recipient,
    }),
    face: hold.waitsOnYou ? undefined : hold.who,
    why,
  };
}

function taskStatus(
  t: Translate,
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
  primaryRequestId?: string,
): Status {
  switch (task.state) {
    case "planned": {
      const word = taskStatusLabel(t, task.state);
      const on = day(task.state_changed_at, clock);
      const reason = task.state_reason;
      return {
        kind: "planned",
        tone: "quiet",
        word,
        why: reason
          ? t("web.tasks.taskPage.returnedToPlanned", { date: on, reason })
          : t("web.tasks.taskPage.sinceDate", { date: on }),
      };
    }
    case "working": {
      const quiet = isQuietTask(task);
      return {
        kind: "now",
        tone: quiet ? "quiet" : "live",
        word: quiet
          ? (quietWords(task) ?? taskStatusLabel(t, "quiet"))
          : taskStatusLabel(t, "working"),
        why: quiet
          ? ""
          : t("web.tasks.taskPage.updatedAgo", {
              age: age(task.last_activity_at, clock),
            }),
      };
    }
    case "waiting":
      return waitingStatus(t, task, reader, clock, primaryRequestId);
    case "done":
      return settledStatus(t, task, clock, "delivered", "ok");
    case "failed":
      return settledStatus(t, task, clock, "failed", "off");
    case "canceled":
      return settledStatus(t, task, clock, "canceled", "quiet");
  }
}

export interface TaskFileOptions {
  fileHref?: (fileId: string, version?: number) => string | undefined;
  fileThumbnail?: (file: {
    id: string;
    key: string;
    file_name: string;
    version?: number;
  }) => string | undefined;
  fileThumbnailPreview?: (file: {
    id: string;
    key: string;
    name: string;
    kind?: string;
    size?: number;
    version?: number;
    version_id?: string;
  }) => FileThumbnailPreview | undefined;
  downloadUrl?: (fileId: string, version?: number) => FileRecord["download"];
  hiddenRuns?: ReadonlyMap<string, number>;
  unavailableHidden?: ReadonlySet<string>;
  t?: Translate;
  clock?: TaskClock;
}

function isPersonFile(file: TaskFile) {
  return "added_by" in file && file.added_by !== undefined;
}

export function taskFile(
  file: TaskFile,
  task: TaskDetail,
  {
    fileHref,
    fileThumbnail,
    fileThumbnailPreview,
    downloadUrl,
    t,
    clock,
  }: TaskFileOptions = {},
): FileRecord {
  const record = {
    id: file.id,
    spaceId: task.space.id,
    taskId: task.task_id,
  };
  if ("link" in file) {
    const { address, title, reports } = file.link;
    const cantOpenNotice =
      t && clock
        ? formatLinkReports(t, formats(clock.locale, clock.timeZone), reports)
        : undefined;
    return {
      ...record,
      title: title ?? address.replace(/^https?:[/\\]*/iu, ""),
      kind: "link",
      group: "links",
      summary: file.summary ?? "",
      host: URL.parse(address)?.host,
      url: address,
      cantOpenNotice,
    };
  }
  const kind = fileNameKind(file.file_name);
  return {
    ...record,
    title: file.file_name,
    filename: file.file_name,
    href: fileHref?.(file.id, file.version),
    thumbnail: previewsAsImage(file.file_name)
      ? fileThumbnail?.(file)
      : undefined,
    thumbnailPreview: fileThumbnailPreview?.({
      id: file.id,
      key: file.key,
      name: file.file_name,
      size: file.size,
      version: file.version,
      version_id: file.version_id,
    }),
    kind,
    group: file.role === "requested" ? "review" : "support",
    size: file.size,
    version: file.version,
    summary: file.summary ?? "",
    addedBy: file.added_by?.name,
    extracted: file.scanned,
    download: downloadUrl?.(file.id, file.version),
  };
}

function taskChapter(
  t: Translate,
  reader: string | undefined,
  checkpoint: TaskCheckpoint,
  { locale, timeZone, now }: TaskClock,
): HistoryChapter {
  const format = formats(locale, timeZone);
  return {
    number: checkpoint.chapter,
    headline: checkpoint.headline,
    when: `${format.date(checkpoint.at, now)}, ${format.time(checkpoint.at)}`,
    dateTime: checkpoint.at,
    author: agentName(
      t,
      checkpoint.agent.name,
      checkpoint.agent_sponsor,
      reader,
    ),
    harness: checkpoint.agent_vendor?.name,
    body: checkpoint.body ?? undefined,
    steps: checkpoint.steps ?? undefined,
  };
}

/** The server's latest checkpoint has no agent or steps; only a loaded checkpoint does. */
function latestCheckpoint(
  t: Translate,
  reader: string | undefined,
  { latest_checkpoint: latest }: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
): Pick<NowContent, "headline" | "headlineBy" | "headlineByHarness" | "steps"> {
  if (!latest) return {};
  const loaded = checkpoints.find(({ at }) => at === latest.at);
  return {
    headline: latest.headline,
    headlineBy: loaded
      ? agentName(t, loaded.agent.name, loaded.agent_sponsor, reader)
      : null,
    headlineByHarness: loaded?.agent_vendor?.name,
    steps: loaded?.steps
      ? { current: loaded.steps.done, total: loaded.steps.of }
      : undefined,
  };
}

function plainLine(text: string): string {
  return text.replace(/\r?\n/gu, " ");
}

function formatDeliverable(
  t: Translate,
  item: Exclude<TaskResult["deliverables"][number], { tombstone: string }>,
  clock?: TaskClock,
): string {
  if (item.link) {
    const cantOpen = clock
      ? formatLinkReports(
          t,
          formats(clock.locale, clock.timeZone),
          item.link.reports,
        )
      : undefined;
    if (cantOpen) {
      return t("web.tasks.taskPage.deliverableLinkReported", {
        key: item.key,
        title: item.title,
        address: item.link.address,
        notice: cantOpen,
      });
    }
    return t("web.tasks.taskPage.deliverableLink", {
      key: item.key,
      title: item.title,
      address: item.link.address,
    });
  }
  return t("web.tasks.taskPage.deliverableFile", {
    key: item.key,
    title: item.title,
  });
}

function formatDecision(
  t: Translate,
  item: TaskResult["decisions"][number],
): string {
  const details = [
    item.reason,
    item.alternatives_ruled_out &&
      t("web.tasks.taskPage.alternativesRuledOut", {
        value: item.alternatives_ruled_out,
      }),
    item.dead_ends &&
      t("web.tasks.taskPage.deadEnds", { value: item.dead_ends }),
  ].filter(Boolean);
  return details.length > 0
    ? `- ${t("web.tasks.taskPage.decisionWithReason", {
        choice: item.choice,
        reason: details.join("; "),
      })}`
    : `- ${item.choice}`;
}

function formatVerified(
  t: Translate,
  item: TaskResult["verified"][number],
  clock?: TaskClock,
): string {
  const evidence = item.evidence_tombstone
    ? plainLine(
        clock
          ? fileTombstoneText(t, item.evidence_tombstone, clock)
          : item.evidence_tombstone.tombstone,
      )
    : item.evidence;
  return evidence
    ? t("web.tasks.taskPage.verifiedItemEvidence", {
        key: item.key,
        what: item.what,
        stateLine: item.state_line,
        evidence,
      })
    : t("web.tasks.taskPage.verifiedItem", {
        key: item.key,
        what: item.what,
        stateLine: item.state_line,
      });
}

/** A note in the agent's words, then what to do if it comes to pass, as two sentences. */
function openNoteText(
  t: Translate,
  { text, if_happens }: TaskResult["open"][number],
): string {
  if (!if_happens) return text;
  const words = text.trimEnd();
  const stop = /[.!?…。！？]["'”’)\]]*$/u.test(words) ? "" : ".";
  return t("web.tasks.taskPage.ifThatHappens", {
    words,
    stop,
    next: if_happens,
  });
}

/** The structured result rendered as Markdown, or its headline when only that is present. */
function resultText(
  t: Translate,
  result: TaskResult | null,
  clock?: TaskClock,
  checks: "full" | "summary" = "full",
  includeVerified = true,
) {
  if (!result) return undefined;
  const sections: string[] = [];
  const deliverables = result.deliverables.filter(
    (
      item,
    ): item is Exclude<
      TaskResult["deliverables"][number],
      { tombstone: string }
    > => !("tombstone" in item),
  );
  const fileSections = [
    [
      t("web.tasks.taskPage.sectionDeliverables"),
      deliverables.filter((item) => item.role !== "supporting"),
    ],
    [
      t("web.tasks.taskPage.fileGroup", { group: "support" }),
      deliverables.filter((item) => item.role === "supporting"),
    ],
  ] as const;
  for (const [heading, files] of fileSections) {
    if (files.length === 0) continue;
    sections.push(
      `## ${heading}\n\n${files.map((item) => formatDeliverable(t, item, clock)).join("\n")}`,
    );
  }
  if (result.decisions.length > 0) {
    sections.push(
      `## ${t("web.tasks.taskPage.sectionDecisions")}\n\n${result.decisions.map((item) => formatDecision(t, item)).join("\n")}`,
    );
  }
  const verified =
    checks === "summary"
      ? result.verified
      : result.verified.filter((item) => !item.evidence_tombstone);
  if (includeVerified && verified.length > 0) {
    const count = result.verified_count ? `${result.verified_count}\n\n` : "";
    const lines = verified.map((item) =>
      checks === "summary"
        ? t("web.tasks.taskPage.verifiedItemSummary", {
            what: item.what,
            stateLine: item.state_line,
          })
        : formatVerified(t, item, clock),
    );
    sections.push(
      `## ${t("web.tasks.taskPage.sectionVerified")}\n\n${count}${lines.join("\n")}`,
    );
  }
  if (result.open.length > 0) {
    const notes = result.open.map((note) => `- ${openNoteText(t, note)}`);
    sections.push(
      `## ${t("web.tasks.taskPage.sectionOpen")}\n\n${notes.join("\n")}`,
    );
  }
  if (result.next?.trim()) {
    sections.push(
      `## ${t("web.tasks.taskPage.sectionNext")}\n\n${result.next.trim()}`,
    );
  }
  if (result.confidence) {
    sections.push(
      `## ${t("web.tasks.taskPage.sectionConfidence")}\n\n${t("web.tasks.taskPage.decisionWithReason", { choice: t("web.tasks.taskPage.confidenceShortLabel", { level: result.confidence.level }), reason: result.confidence.reason })}`,
    );
  }
  if (sections.length > 0) return sections.join("\n\n");
  return result.headline?.trim() || undefined;
}

function resultNotices(
  t: Translate,
  result: TaskResult | null,
  clock?: TaskClock,
): string[] {
  if (!result) return [];
  const deliverables = result.deliverables
    .filter(
      (item): item is Extract<typeof item, { tombstone: string }> =>
        "tombstone" in item,
    )
    .map((item) =>
      plainLine(
        `${item.key} ${item.name} — ${clock ? fileTombstoneText(t, item, clock) : item.tombstone}`,
      ),
    );
  const verified = result.verified
    .filter((item) => Boolean(item.evidence_tombstone))
    .map((item) => formatVerified(t, item, clock).replace(/^- /u, ""));
  return [...deliverables, ...verified];
}

/** A finished result's words, without what its page shows elsewhere. */
function deliveredText(
  t: Translate,
  result: TaskResult,
  placedNotes?: ReadonlySet<number>,
  clock?: TaskClock,
  includeVerified = true,
) {
  return resultText(
    t,
    {
      ...result,
      headline: null,
      confidence: null,
      deliverables: result.deliverables.filter(
        (item) => "link" in item && Boolean(item.link),
      ),
      open: result.open.filter((_, index) => !placedNotes?.has(index)),
    },
    clock,
    "summary",
    includeVerified,
  );
}

function deliveredNotices(
  t: Translate,
  result: TaskResult,
  clock: TaskClock,
): string[] {
  return result.deliverables
    .filter(
      (item): item is Extract<typeof item, { tombstone: string }> =>
        "tombstone" in item && item.role === "link",
    )
    .map((item) =>
      plainLine(
        `${item.key} ${item.name} — ${fileTombstoneText(t, item, clock)}`,
      ),
    );
}

/** Where a task's linked records live; a record with no address is drawn without one. */
export interface TaskLinkHrefs {
  task: (key: string) => string | undefined;
  knowledge: (path: string) => string | undefined;
}

function blockedStatus(t: Translate, { flags }: TaskDetail) {
  const [first, ...rest] = flags.filter(
    ({ kind }) => kind === "blocked" || kind === "upstream_canceled",
  );
  if (!first) return undefined;
  return rest.length > 0
    ? t("web.tasks.taskPage.blockedMore", {
        first: first.words,
        count: rest.length,
      })
    : first.words;
}

function taskReference(
  t: Translate,
  link: TaskDetail["blocked_by"][number],
  hrefs: TaskLinkHrefs | undefined,
  reader: string | undefined,
) {
  return {
    label: link.title,
    href: hrefs?.task(link.key) ?? "",
    agent: link.agent_name
      ? agentName(t, link.agent_name, link.agent_sponsor, reader)
      : undefined,
    harness: link.agent_vendor?.name,
    state: taskStatusLabel(t, link.quiet ? "quiet" : link.state),
  };
}

/** The page's Sub-tasks section, absent while the task has none. */
function subtaskContent(
  t: Translate,
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
  reader: string | undefined,
) {
  if (!task.subtasks) return undefined;
  return {
    items: task.subtasks.map((link) => taskReference(t, link, hrefs, reader)),
    more: task.more_subtasks,
  };
}

function agentMarks(
  t: Translate,
  reader: string | undefined,
  task: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
  selected?: TaskResultVersion,
  result?: TaskResult | null,
): Record<string, TaskActor> {
  const agent = taskPageAgent(task);
  const names = [
    selected
      ? {
          name: selected.agent_name,
          sponsor: taskOwnerSponsor(task, selected.agent_sponsor),
        }
      : agent,
    ...(!selected
      ? [
          {
            name: task.planner_agent_name,
            sponsor: task.planner_agent_sponsor,
          },
          {
            name: task.state_changed_agent_name,
            sponsor: task.state_changed_agent_sponsor,
          },
        ]
      : []),
    ...checkpoints.map(({ agent, agent_sponsor }) => ({
      name: agent.name,
      sponsor: agent_sponsor,
    })),
    ...[...task.blocked_by, ...task.blocks, ...(task.subtasks ?? [])].map(
      ({ agent_name, agent_sponsor }) => ({
        name: agent_name,
        sponsor: agent_sponsor,
      }),
    ),
    ...(result?.verified.flatMap(({ outcomes }) =>
      outcomes.flatMap(({ by }) => (by.kind === "agent" ? [by] : [])),
    ) ?? []),
  ];
  return Object.fromEntries(
    names.flatMap(({ name, sponsor }) =>
      name
        ? [
            [
              agentName(t, name, sponsor, reader),
              { agent: true, initials: name },
            ],
          ]
        : [],
    ),
  );
}

function parentFacts(
  t: Translate,
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
): Fact[] {
  if (!task.parent) return [];
  const { key } = task.parent;
  return [
    {
      id: "parent",
      label: t("web.tasks.taskPage.partOfLabel"),
      value: key,
      href: hrefs?.task(key),
    },
  ];
}

function plannedContent(
  t: Translate,
  task: TaskDetail,
  hrefs: TaskLinkHrefs | undefined,
  reader: string | undefined,
) {
  const references = (links: TaskDetail["blocked_by"]) =>
    links.map((link) => {
      const row = taskReference(t, link, hrefs, reader);
      return { ...row, agent: row.agent ?? t("web.tasks.taskPage.agentLabel") };
    });
  return {
    brief: task.brief ?? undefined,
    status: blockedStatus(t, task),
    blockedBy: references(task.blocked_by),
    blocks: references(task.blocks),
    knowledge: task.knowledge.map(({ path, removed }) => ({
      label: path,
      href: hrefs?.knowledge(path) ?? "",
      removed,
    })),
  };
}

function sentenceStart(text: string): string {
  const [first] = text;
  return first ? first.toUpperCase() + text.slice(first.length) : text;
}

function taskContent(
  t: Translate,
  task: TaskDetail,
  checkpoints: readonly TaskCheckpoint[],
  {
    result,
    notices,
    hrefs,
    reader,
    files,
    fileOptions,
    followUpPrompt,
  }: {
    result?: string;
    notices?: readonly string[];
    hrefs?: TaskLinkHrefs;
    reader?: string;
    files: readonly TaskFile[];
    fileOptions?: TaskFileOptions;
    followUpPrompt?: string;
  },
): TaskPageViewProps["content"] {
  const actor = stateActor(t, task, reader);
  const plainNotices = notices?.length ? notices : undefined;
  switch (task.state) {
    case "planned":
      return { planned: plannedContent(t, task, hrefs, reader) };
    case "working":
    case "waiting":
      return {
        now: {
          ...latestCheckpoint(t, reader, task, checkpoints),
          result,
          notices: plainNotices,
          drafts: files
            .filter((file) => !isPersonFile(file))
            .map((file) => {
              const record = taskFile(file, task, fileOptions);
              const {
                id,
                title,
                kind,
                thumbnailPreview,
                size,
                host,
                url,
                href,
                cantOpenNotice,
              } = record;
              const unscanned =
                record.kind !== "link" && Boolean(fileWarning(t, record));
              return {
                id,
                label: title,
                kind,
                thumbnailPreview,
                size,
                unscanned,
                cantOpenNotice,
                host,
                ...(url !== undefined
                  ? { url }
                  : href !== undefined
                    ? { href }
                    : {}),
              };
            }),
        },
      };
    case "done":
      return { delivered: {} };
    case "failed": {
      const systemReason =
        !task.failure?.reason && Boolean(task.state_reason_code);
      const failure = task.failure?.reason ?? task.state_reason ?? undefined;
      return {
        failed: {
          failure: systemReason && failure ? sentenceStart(failure) : failure,
          failureBy:
            task.failure?.source === "rule" || systemReason ? null : actor.name,
          failureByHarness: systemReason ? undefined : actor.harness,
          tried: task.failure?.tried ?? undefined,
          needs: task.failure?.needs ?? undefined,
          next: task.failure?.next ?? undefined,
          result,
          notices: plainNotices,
        },
      };
    }
    case "canceled": {
      const agentWords = task.cancel_reason?.words.trim()
        ? task.cancel_reason.words
        : undefined;
      const systemReason = !agentWords && Boolean(task.state_reason_code);
      const why = agentWords ?? task.state_reason ?? undefined;
      return {
        canceled: {
          actor: systemReason ? null : actor.name,
          actorHarness: systemReason ? undefined : actor.harness,
          // An agent's cancel keeps its words apart; its state reason is the server's phrase.
          why: systemReason && why ? sentenceStart(why) : why,
          sideEffect: task.side_effects ?? undefined,
          followUpPrompt,
          result,
          notices: plainNotices,
        },
      };
    }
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
  t: Translate,
  reader: string | undefined,
  {
    asker,
    requester_agent_name: name,
  }: Pick<TaskRequestDetail, "asker" | "requester_agent_name">,
  agent: { name: string; bareName?: string; harness?: string },
  formerMember: string,
): { name: string; bareName?: string; harness?: string } {
  if (asker?.kind === "person") return { name: asker.name ?? formerMember };
  return name
    ? {
        name: agentName(t, name, asker?.sponsor, reader),
        bareName: name,
        harness: asker?.vendor?.name,
      }
    : agent;
}

function waitingAsk(
  t: Translate,
  task: TaskDetail,
  reader: string | undefined,
  clock: TaskClock,
  request: TaskRequestDetail | undefined,
  requestHref?: (key: string) => string | undefined,
): Ask | undefined {
  if (!request || !request.words) return undefined;
  const waitingItem = task.waiting_requests.find(({ id }) => id === request.id);
  if (!waitingItem) return undefined;
  const isReader = Boolean(reader && request.waits_on?.id === reader);
  const { words } = request;
  const agent = taskPageAgent(task);
  const {
    name: who,
    bareName,
    harness,
  } = requester(
    t,
    reader,
    request,
    {
      name: agent.name
        ? agentName(t, agent.name, agent.sponsor, reader)
        : task.person,
      bareName: agent.name ?? undefined,
      harness: agent.harness,
    },
    t("web.tasks.taskPage.formerMember"),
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
      blocking: waitingItem.blocking,
      who,
      bareName,
      harness,
      verb: t("web.tasks.taskPage.askedVerb"),
      age: askedAge,
      ...requestLink,
      title: words.question,
      short: words.question,
      act: t("web.tasks.taskPage.answerAct"),
      options: words.options,
      optionOnly: Boolean(words.take_option_id),
      note: words.take_option_id ? (words.why ?? undefined) : undefined,
      answerer,
      meanwhile: words.meanwhile,
      fallback: words.if_no_answer?.text,
      fallbackBy: ifNoAnswerBy(
        words.if_no_answer?.by,
        clock.locale,
        clock.now,
        clock.timeZone,
      ),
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
      blocking: waitingItem.blocking,
      who,
      bareName,
      harness,
      verb: t("web.tasks.taskPage.askedForApprovalVerb"),
      age: askedAge,
      ...requestLink,
      title: words.action,
      short: words.action,
      act: t("web.tasks.taskPage.approveAct"),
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
        ...(request.short_link ? { stepUpHref: request.short_link } : {}),
      },
    };
  }
  return undefined;
}

function failedRetryAsk(
  t: Translate,
  task: TaskDetail,
  isSponsor: boolean,
  clock: TaskClock,
  taskHref?: string,
): Ask | undefined {
  if (task.state !== "failed" || !isSponsor) return undefined;
  const { name, harness, sponsor } = taskAgent(task);
  const agent = name && agentName(t, name, sponsor, task.person_id);
  const target = taskHref ? `${task.key}: ${taskHref}` : task.key;
  const nextStep = task.failure?.next?.trim();
  const needs = task.failure?.needs?.trim();
  const prompt = t("web.tasks.taskPage.retryPrompt", {
    target,
    hasNext: nextStep ? "yes" : "no",
    next: nextStep ?? "",
    hasNeeds: needs ? "yes" : "no",
    needs: needs ?? "",
  });
  return {
    taskId: task.task_id,
    spaceId: task.space.id,
    id: "retry",
    kind: "prompt",
    who: agent ?? task.person,
    harness,
    verb: t("web.tasks.taskPage.stoppedVerb"),
    age: age(task.ended_at ?? task.state_changed_at, clock),
    title: agent
      ? t("web.tasks.taskPage.retryTitleWithAgent", { agent })
      : t("web.tasks.taskPage.retryTitle"),
    short: agent
      ? t("web.tasks.taskPage.retryShortWithAgent", { agent })
      : t("web.tasks.taskPage.retryShort"),
    act: t("web.tasks.taskReview.copyPromptShort"),
    prompt: {
      button: t("web.tasks.taskPage.retryButton"),
      text: prompt,
      hint: agent
        ? t("web.tasks.taskPage.pasteInNamedAgentChat", { agent })
        : t("web.tasks.taskPage.pasteInAgentChat"),
    },
  };
}

export interface InitialHold {
  answer: AnswerRecord;
  holdKey: string;
  remainingMs: number;
}

export function waitingHoldEntry(
  t: Translate,
  task: TaskDetail,
  request: TaskRequestDetail | undefined,
  clock: TaskClock,
): InitialHold | null {
  const answer = waitingHoldAnswer(t, task, request, clock);
  if (!answer || !request?.hold || request.hold.kind !== "pick") return null;
  if (request.hold.state !== "held") return null;
  const remainingMs = Math.max(
    0,
    Date.parse(request.hold.deadline) - Date.parse(request.hold.server_time),
  );
  return {
    answer,
    remainingMs,
    holdKey: `${answer.id}:${String(answer.requestVersion ?? "")}:${request.hold.id}:${request.hold.option.id}:${request.hold.deadline}`,
  };
}

export function waitingHoldAnswer(
  t: Translate,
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
    holdId: request.hold.id,
    optionId: request.hold.option.id,
    words: request.hold.option.label,
    date: day(request.hold.server_time, clock),
    due: clock.now + remaining,
    channel: t("web.tasks.taskPage.onTheWeb"),
  };
}

/** A task as its page draws it, from the server's answers alone. */
export function projectTask(
  record: TaskDetail,
  {
    t,
    reader,
    space,
    writable,
    clock,
    checkpoints,
    result,
    selectedRow,
    verdicts = resolveTaskVerdicts(record),
    fileHref,
    fileThumbnail,
    fileThumbnailPreview,
    waitingRequest,
    reviewRequest,
    offerFact,
    taskHref,
    taskShortLink,
    requestHref,
    linkHrefs,
    downloadUrl,
    placedNotes,
    documents = [],
    files = record.files,
    hiddenRuns,
    unavailableHidden,
  }: {
    t: Translate;
    /** The reader's person ID, when the server gives it. */
    reader: string | undefined;
    space: TaskSpaceAccess;
    writable: boolean;
    clock: TaskClock;
    checkpoints: readonly TaskCheckpoint[];
    /** The result of the version on screen, or null before the first write. */
    result: TaskResult | null;
    /** Saved version selected from history or during rework, when not current. */
    selectedRow?: TaskResultVersion;
    verdicts?: ResolvedTaskVerdicts;
    waitingRequest?: TaskRequestDetail;
    /** The open review of the current result, with what was taken back on it. */
    reviewRequest?: TaskRequestDetail;
    offerFact?: Fact;
    taskHref?: string;
    taskShortLink?: string;
    requestHref?: (key: string) => string | undefined;
    linkHrefs?: TaskLinkHrefs;
    placedNotes?: ReadonlySet<number>;
    /** The files the reader opens in tabs of their own. */
    documents?: readonly { id: string }[];
    files?: readonly TaskFile[];
    hiddenRuns?: ReadonlyMap<string, number>;
    unavailableHidden?: ReadonlySet<string>;
  } & TaskFileOptions,
) {
  const task = verdicts.task;
  const earlierVerdicts = projectEarlierVerdicts(t, verdicts.earlier, clock);
  const isSponsor = isTaskSponsor(task, reader);
  const completed = selectedRow !== undefined || task.state === "done";
  const fileOptions: TaskFileOptions = {
    fileHref,
    fileThumbnail,
    fileThumbnailPreview,
    downloadUrl,
    hiddenRuns,
    unavailableHidden,
    t,
    clock,
  };

  if (completed) {
    const agentGone = !selectedRow && task.agent_active === false;
    const review = projectCompletedReview(t, task, {
      selected: selectedRow,
      verdict: verdicts.versions.get(
        selectedRow?.version ?? task.result_version,
      ),
      reader,
      space,
      writable,
      isSponsor,
      clock,
      taskShortLink,
    });
    const completedResult = result;
    const actors = agentMarks(
      t,
      reader,
      task,
      checkpoints,
      selectedRow,
      completedResult,
    );
    const facts: Fact[] = [
      ...goalFacts(t, task),
      {
        id: "agent",
        label: t("web.tasks.taskPage.agentLabel"),
        value: review.maker,
        who: review.maker,
        harness: review.makerHarness,
      },
      ...(!selectedRow && task.review_request
        ? [
            waitFact(
              t,
              task.review_request,
              reader,
              clock,
              requestHref?.(task.review_request.key),
            ),
          ]
        : []),
      ...task.waiting_requests
        .filter((req) => req.id !== task.review_request?.id)
        .map((req) =>
          waitFact(
            t,
            req,
            reader,
            clock,
            requestHref?.(req.key),
            task.state === "done",
          ),
        ),
      ...parentFacts(t, task, linkHrefs),
    ];
    const scene: Scene = {
      id: task.task_id,
      spaceId: task.space.id,
      key: task.key,
      title: task.title,
      space: task.space.slug,
      spaceName: task.space.name,
      viewer: isSponsor ? task.person : "",
      sponsor: task.person,
      sponsorFormer: task.person_former,
      agent: review.maker,
      agentGone,
      nextAttemptPrompt: agentGone ? review.ask?.prompt?.text : undefined,
      personIsAgentSponsor:
        !selectedRow && taskAgent(task).sponsor?.id === task.person_id,
      harness: review.makerHarness,
      status: review.sceneStatus,
      ...review.status,
      facts,
      headline: completedResult?.headline?.trim() || undefined,
      ask:
        agentGone && review.sceneStatus === "returned" ? undefined : review.ask,
      comments: 0,
    };
    const resultFiles = completedResult
      ? deliverableFiles(completedResult.deliverables, task, {
          ...fileOptions,
          t,
          clock,
        })
      : [];
    const addedFiles = selectedRow
      ? []
      : files
          .filter(isPersonFile)
          .map((file) => taskFile(file, task, fileOptions));
    // A result waiting for review opens on its file, not on a summary.
    const opensOnFile =
      review.ask?.kind === "verdict" &&
      (documents.length > 0 ||
        resultFiles.some(({ group }) => group === "review"));
    const historyLocations = projectHistoryLocations(
      completedResult,
      checkpoints,
    );
    const hasReviewItems =
      documents.length > 0 ||
      resultFiles.some(({ group }) => group === "review");
    const hidesVerified =
      !opensOnFile &&
      !hasReviewItems &&
      review.canDecideResult &&
      (review.ask?.kind === "verdict" || review.sceneStatus === "delivered");
    return {
      scene,
      isSponsor,
      hearsNextChat: task.hears_next_chat,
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
      takenBackDecisions:
        !selectedRow && reviewRequest?.id === task.review_request?.id
          ? takenBackWords(t, reviewRequest?.taken_back_decisions)
          : undefined,
      returnReason: undefined,
      returnTag: undefined,
      content: {
        delivered:
          completedResult && !opensOnFile
            ? {
                markdown: deliveredText(
                  t,
                  completedResult,
                  placedNotes,
                  clock,
                  !hidesVerified,
                ),
                notices: deliveredNotices(t, completedResult, clock),
              }
            : {},
        subtasks: subtaskContent(t, task, linkHrefs, reader),
        history: checkpoints.map((checkpoint) =>
          taskChapter(t, reader, checkpoint, clock),
        ),
      },
      files: [...resultFiles, ...addedFiles],
      tested: completedResult
        ? projectTested(
            t,
            reader,
            completedResult.verified,
            review.maker,
            clock,
            review.makerHarness,
          )
        : [],
      verifiedCount: completedResult?.verified_count,
      confidence: completedResult?.confidence
        ? {
            level: t("web.tasks.taskPage.confidenceLabel", {
              level: completedResult.confidence.level,
            }),
            words: completedResult.confidence.reason,
          }
        : undefined,
      details: projectDetails(t, completedResult, placedNotes),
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

  const { name, harness, sponsor } = taskPageAgent(task);
  const agent = name ? agentName(t, name, sponsor, reader) : task.person;
  const ask =
    waitingAsk(t, task, reader, clock, waitingRequest, requestHref) ??
    failedRetryAsk(t, task, isSponsor, clock, taskHref);
  const claimLapsed = task.flags.some(({ kind }) => kind === "claim_lapsed");
  const scene: Scene = {
    id: task.task_id,
    spaceId: task.space.id,
    key: task.key,
    title: task.title,
    space: task.space.slug,
    spaceName: task.space.name,
    // Keep viewer strictly for the sponsor so namesakes do not resolve as "you".
    viewer: isSponsor ? task.person : "",
    sponsor: task.person,
    sponsorFormer: task.person_former,
    agent,
    harness,
    personIsAgentSponsor: sponsor?.id === task.person_id,
    status: task.state,
    ...taskStatus(t, task, reader, clock, waitingRequest?.id),
    facts: [
      ...taskFacts(
        t,
        task,
        reader,
        clock,
        requestHref,
        waitingRequest?.id,
        offerFact,
      ),
      ...parentFacts(t, task, linkHrefs),
    ],
    headline: result?.headline ?? undefined,
    ask,
    claimLapsed,
    claimLapsedSince:
      claimLapsed && task.claim?.lapsed && task.claim.lapses_at
        ? lapsedSince(task.claim.lapses_at, clock)
        : undefined,
    comments: 0,
  };
  const actors = agentMarks(t, reader, task, checkpoints);
  const activeRework = task.state === "working" || task.state === "waiting";
  const followUpPrompt =
    task.state === "canceled" && writable && canActInSpace(space)
      ? t("web.tasks.taskPage.retryPrompt", {
          target: taskHref ? `${task.key}: ${taskHref}` : task.key,
          hasNext: "no",
          next: "",
          hasNeeds: "no",
          needs: "",
        })
      : undefined;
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
    earlierVerdicts,
    returnReason: activeRework ? (task.return_reason ?? undefined) : undefined,
    returnTag:
      activeRework && task.return_tag
        ? returnTagLabel(t, task.return_tag)
        : undefined,
    content: {
      ...taskContent(t, task, checkpoints, {
        result: resultText(t, result, clock),
        notices: resultNotices(t, result, clock),
        hrefs: linkHrefs,
        reader,
        files,
        fileOptions,
        followUpPrompt,
      }),
      subtasks: subtaskContent(t, task, linkHrefs, reader),
      history: checkpoints.map((checkpoint) =>
        taskChapter(t, reader, checkpoint, clock),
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

function projectDetails(
  t: Translate,
  result: TaskResult | null,
  placedNotes?: ReadonlySet<number>,
) {
  if (!result) {
    return { next: "", decisions: [], deadEnds: [], notes: [] };
  }
  return {
    next: result.next?.trim() ?? "",
    decisions: result.decisions.map((decision) =>
      formatDecisionDetail(t, decision),
    ),
    deadEnds: result.decisions
      .map((decision) => decision.dead_ends?.trim() ?? "")
      .filter(Boolean),
    notes: result.open
      .filter((_, index) => !placedNotes?.has(index))
      .map((note) => openNoteText(t, note)),
  };
}

function formatDecisionDetail(
  t: Translate,
  decision: TaskResult["decisions"][number],
): string {
  const parts = [decision.choice];
  if (decision.reason)
    parts[0] = t("web.tasks.taskPage.decisionWithReason", {
      choice: decision.choice,
      reason: decision.reason,
    });
  if (decision.alternatives_ruled_out) {
    parts.push(
      t("web.tasks.taskPage.ruledOut", {
        value: decision.alternatives_ruled_out,
      }),
    );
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
      const tombstone =
        options.t && options.clock
          ? fileTombstoneText(options.t, item, options.clock)
          : item.tombstone;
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
        summary: "",
        preview: "none",
        tombstone,
      };
    }
    if ("link" in item && item.link) {
      const { address, title, reports } = item.link;
      const cantOpenNotice =
        options.t && options.clock
          ? formatLinkReports(
              options.t,
              formats(options.clock.locale, options.clock.timeZone),
              reports,
            )
          : undefined;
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
        cantOpenNotice,
      };
    }
    const kind = fileNameKind(item.name || item.title);
    return {
      id: item.id,
      spaceId: task.space.id,
      taskId: task.task_id,
      title: item.title,
      filename: item.title,
      href:
        item.version === undefined
          ? undefined
          : options.fileHref?.(item.id, item.version),
      thumbnail:
        previewsAsImage(item.name || item.title) && item.version !== undefined
          ? options.fileThumbnail?.({
              id: item.id,
              key: item.key,
              file_name: item.name || item.title,
              version: item.version,
            })
          : undefined,
      thumbnailPreview: options.fileThumbnailPreview?.({
        id: item.id,
        key: item.key,
        name: item.name || item.title,
        kind: item.kind,
        size: item.size ?? undefined,
        version: item.version,
        version_id: item.version_id,
      }),
      kind,
      group: item.role === "requested" ? "review" : "support",
      size: item.size ?? undefined,
      version: item.version,
      summary: item.summary ?? "",
      extracted: item.scanned,
      hiddenRuns:
        item.version !== undefined
          ? options.hiddenRuns?.get(`${item.id}:${String(item.version)}`)
          : undefined,
      hiddenRunsUnavailable:
        item.version !== undefined
          ? options.unavailableHidden?.has(`${item.id}:${String(item.version)}`)
          : undefined,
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
  t: Translate,
  reader: string | undefined,
  verified: TaskResult["verified"],
  fallbackAgent: string,
  clock: TaskClock,
  fallbackHarness?: string,
): Tested[] {
  const verifier = (
    by: TaskResult["verified"][number]["outcomes"][number]["by"],
  ) =>
    by.kind === "agent" ? agentName(t, by.name, by.sponsor, reader) : by.name;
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
      stateLine:
        item.state === "not_run" || outcome?.by.kind === "person"
          ? item.state_line
          : t("web.tasks.taskReview.testedMetaFallback", {
              state,
              first: outcome ? verifier(outcome.by) : fallbackAgent,
            }),
      claimedOutcome: item.outcome,
      claimedBy: item.outcome === "not_run" ? undefined : fallbackAgent,
      claimHarness: fallbackHarness,
      evidence: item.evidence ?? undefined,
      evidenceFileKey: item.evidence_file_key,
      evidenceTombstone: item.evidence_tombstone
        ? fileTombstoneText(t, item.evidence_tombstone, clock)
        : undefined,
      who: outcome
        ? verifier(outcome.by)
        : item.state === "not_run"
          ? undefined
          : fallbackAgent,
      whoKind:
        outcome?.by.kind ?? (item.state === "not_run" ? undefined : "agent"),
      whoId: outcome?.by.id,
      harness: outcome ? outcome.by.vendor?.name : fallbackHarness,
      words: outcome?.note ?? undefined,
      outcomeEvidence: outcome?.evidence ?? undefined,
      when: outcome?.at ? day(outcome.at, clock) : undefined,
      outcomes: item.outcomes.map((entry) => ({
        id: entry.id,
        pass: entry.pass,
        by: {
          ...entry.by,
          name: verifier(entry.by),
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

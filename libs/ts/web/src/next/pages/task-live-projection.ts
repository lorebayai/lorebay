import { agentName } from "../../agent-name";
import type { AvatarStackPerson } from "@lorebay/ui/avatar";
import { formats as readerFormats } from "@lorebay/ui/format";
import { fileTombstoneText } from "@lorebay/ui/file-tombstone";
import type { Translate } from "@lorebay/ui/messages";

import type { TaskDetail, TaskSummary } from "../../api/tasks";
import { recordKey, type Outline, type Person } from "../../live/live-outline";
import type {
  TaskLiveChapter,
  TaskLiveChild,
  TaskLiveFile,
  TaskLiveQuestion,
  TaskLiveRecord,
  TaskLiveScene,
} from "../../views/spaces/outlines/task-live-view/model";
import { initials } from "../../views/people/members/model";
import {
  age,
  projectTested,
  requester,
  taskAgent,
  taskFile,
  type TaskClock,
} from "./task-projection";
import { standingVerdict } from "./task-review";

type OutlineObject = Outline["objects"][number];
type OutlineFile = NonNullable<NonNullable<Outline["header"]>["files"]>[number];
type OutlineRequest = NonNullable<
  NonNullable<Outline["header"]>["waits"]
>[number];

export const CHAPTER = /^[1-9]\d{0,8}$/u;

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
    // A summary leaves out an unknown tool, so the first read's must not outlive it.
    ...(header.summary && {
      agent_vendor: header.summary.agent_vendor,
      planner_agent_vendor: header.summary.planner_agent_vendor,
    }),
    parent: header.summary?.parent ?? detail.parent,
    goal:
      header.summary && "goal" in header.summary
        ? header.summary.goal
        : detail.goal,
    started_at: header.started_at ?? detail.started_at,
    ended_at: header.ended_at === undefined ? detail.ended_at : header.ended_at,
    result: header.draft ?? detail.result,
    waiting_requests: (header.waits ?? []).map(waitingItem),
  };
}

export function waitingItem(request: OutlineRequest) {
  return {
    id: request.id,
    key: request.key ?? "",
    kind: request.kind,
    blocking: request.blocking,
    waits_on: request.waits_on,
    asked_at: request.created_at,
  };
}

export function decided(
  { kind, resolution, decided_by }: OutlineRequest,
  t: Translate,
) {
  const decision = resolution?.decision;
  const decisionKey =
    kind === "question" && decision === "decline_request"
      ? "decline_request_question"
      : (decision ?? "");
  const mark = decision
    ? t("web.tasks.taskPage.liveDecisionMark", { decision: decisionKey })
    : t("web.tasks.taskPage.liveResolved");
  return {
    mark,
    by: resolution?.by?.name ?? decided_by,
    answer: resolution?.outcome_bare ? undefined : resolution?.outcome,
  };
}

function elapsed(from: string, to: number, locale: string) {
  const fmt = readerFormats(locale);
  // Rounded up to a minute, as the card's age is.
  const minutes = Math.max(1, Math.floor((to - Date.parse(from)) / 60_000));
  const hours = Math.floor(minutes / 60);
  if (hours >= 24) return fmt.age(minutes);
  if (hours > 0) {
    const remainder = minutes % 60;
    return remainder > 0
      ? `${fmt.age(hours * 60)} ${fmt.age(remainder)}`
      : fmt.age(hours * 60);
  }
  return fmt.age(minutes);
}

function moment(at: string, { locale, timeZone, now }: TaskClock) {
  const format = readerFormats(locale, timeZone);
  return `${format.date(at, now)}, ${format.time(at)}`;
}

function status(task: TaskDetail): TaskLiveScene["status"] {
  switch (task.state) {
    case "planned":
      return "Planned";
    case "waiting":
      return "Waiting on a person";
    case "failed":
      return "Failed";
    case "canceled":
      return "Canceled";
    case "done":
      if (task.review === "declined") return "Declined";
      if (task.review === "changes_requested") return "Returned";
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
  const saved = Map.groupBy(
    objects.filter((row) => row.kind === "file" || row.kind === "link_status"),
    (row) => row.record.id,
  );
  return current
    .map((file): TaskLiveFile => {
      const versions = (saved.get(file.id) ?? []).flatMap((row) =>
        row.record.version === undefined
          ? []
          : [
              {
                version: row.record.version,
                chapter: String(row.chapter),
                record: fileRecord(row.record, source),
              },
            ],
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

export function requestWording({ words, verb }: OutlineRequest, t: Translate) {
  if (words && "question" in words) return words.question;
  if (words && "action" in words) return words.action;
  if (words && "version" in words) {
    return t("web.tasks.taskPage.liveReviewVersion", {
      version: words.version,
    });
  }
  return verb;
}

/** A name the page shows, with the tool its agent works in. */
interface Named {
  name: string;
  harness?: string;
}

function liveAgent(t: Translate, task: TaskSummary, reader: string): Named {
  const { name, harness, sponsor } = taskAgent(task);
  return name
    ? { name: agentName(t, name, sponsor, reader), harness }
    : { name: task.person };
}

function record(
  t: Translate,
  reader: string,
  row: OutlineObject,
  agent: Named,
  clock: TaskClock,
  checks: ReadonlyMap<string, string>,
  testedVersion: number | undefined,
  requestHref: (key: string) => string | undefined,
): TaskLiveRecord | undefined {
  const fmt = readerFormats(clock.locale, clock.timeZone);
  const base = {
    id: recordKey(row),
    revision: row.result_version ?? 1,
    when: moment(row.at, clock),
    actor: agent.name,
    harness: agent.harness,
  };
  switch (row.kind) {
    case "request":
      return {
        ...base,
        kind: "event",
        key: row.record.key ?? undefined,
        keyHref: row.record.key ? requestHref(row.record.key) : undefined,
        ...actorOf(
          requester(
            t,
            reader,
            row.record,
            agent,
            t("web.tasks.taskPage.formerMember"),
          ),
        ),
        title: requestWording(row.record, t),
        mark: t("web.tasks.taskPage.liveRequestMark", {
          kind: isReview(row.record)
            ? "review"
            : row.record.words && "action" in row.record.words
              ? "approval"
              : row.record.kind === "knowledge" ||
                  (row.record.words && "proposals" in row.record.words)
                ? "knowledge"
                : "question",
        }),
      };
    case "outcome": {
      // A withdrawn request closes with nothing decided and no one to name.
      if (!row.record.resolution) return undefined;
      const asked = requestWording(row.record, t);
      const { mark, by, answer } = decided(row.record, t);
      const detailParts = [
        answer && `“${asked}”`,
        row.record.resolution.channel,
      ].filter((part): part is string => Boolean(part));
      return {
        ...base,
        kind: "answer",
        key: row.record.key ?? undefined,
        keyHref: row.record.key ? requestHref(row.record.key) : undefined,
        ...actorOf({ name: by ?? t("web.tasks.taskPage.formerMember") }),
        title: answer ?? asked,
        mark,
        detail: detailParts.length ? fmt.list(detailParts, "dot") : undefined,
      };
    }
    case "request_link":
      return {
        ...base,
        kind: "event",
        key: row.record,
        keyHref: requestHref(row.record),
        title: t("web.tasks.taskPage.liveSignInAsked", { key: row.record }),
      };
    case "decision": {
      const detailParts = [
        row.record.reason,
        row.record.alternatives_ruled_out &&
          t("web.tasks.taskPage.liveRuledOut", {
            value: row.record.alternatives_ruled_out,
          }),
      ].filter((part): part is string => Boolean(part));
      return {
        ...base,
        kind: "decision",
        title: row.record.choice,
        detail: detailParts.length ? fmt.list(detailParts, "dot") : undefined,
        deadEnd: row.record.dead_ends ?? undefined,
      };
    }
    case "verification":
      return {
        ...base,
        kind: "check",
        key: row.record.key,
        testId:
          testedVersion !== undefined && row.result_version === testedVersion
            ? row.record.key
            : undefined,
        title: row.record.what,
        mark: row.record.state_line,
        detail: row.record.evidence_tombstone
          ? fileTombstoneText(t, row.record.evidence_tombstone, clock)
          : (row.record.evidence ?? undefined),
      };
    case "verification_outcome": {
      const { note, pass, evidence, by } = row.record;
      const check = checks.get(checkKey(row.result_version, row.item_key));
      const mark = t("web.tasks.taskPage.liveCheckMark", {
        pass: pass ? "yes" : "no",
      });
      const detailParts = [check && note, evidence].filter(
        (part): part is string => Boolean(part),
      );
      return {
        ...base,
        kind: "check",
        key: row.item_key,
        ...actorOf({
          name:
            by.kind === "agent"
              ? agentName(t, by.name, by.sponsor, reader)
              : by.name,
          harness: by.vendor?.name,
        }),
        title: check ?? note ?? mark,
        mark,
        detail: detailParts.length ? fmt.list(detailParts, "dot") : undefined,
      };
    }
    case "result":
      return {
        ...base,
        kind: "event",
        ...actorOf({
          name: agentName(
            t,
            row.record.agent_name,
            row.record.agent_sponsor,
            reader,
          ),
          harness: row.record.agent_vendor?.name,
        }),
        title:
          row.record.result.headline ??
          t("web.tasks.taskPage.liveResultVersion", {
            version: row.record.version,
          }),
        mark: t("web.tasks.taskPage.versionLabel", {
          version: row.record.version,
        }),
      };
    case "verdict":
      return {
        ...base,
        kind: "event",
        ...actorOf({ name: row.record.by.name }),
        title: row.record.words,
        detail: row.record.reason ?? undefined,
      };
    case "file":
    case "link_status":
      return {
        ...base,
        kind: "file",
        key: row.record.key,
        // A file record opens the version it saved, not the result's.
        revision: row.record.version ?? 1,
        ...actorOf({
          name: agentName(
            t,
            row.record.agent_name,
            row.record.agent_sponsor,
            reader,
          ),
          harness: row.record.agent_vendor?.name,
        }),
        title: row.record.title,
        fileId: row.record.id,
        mark:
          row.kind === "link_status"
            ? row.record.link?.status
            : row.record.version && row.record.version > 1
              ? t("web.tasks.taskPage.versionLabel", {
                  version: row.record.version,
                })
              : undefined,
        detail: row.record.summary,
      };
    default:
      return undefined;
  }
}

function actorOf({ name, harness }: Named) {
  return { actor: name, harness };
}

function checkKey(version: number | undefined, item: string | undefined) {
  return `${String(version)}:${item ?? ""}`;
}

export interface EvidenceTombstoneNotice {
  tombstone: NonNullable<
    NonNullable<TaskDetail["result"]>["verified"][number]["evidence_tombstone"]
  >;
  fileKey?: string;
}

function isErasedNotice(notice: EvidenceTombstoneNotice): boolean {
  return notice.tombstone.tombstone_code === "file_gone.erased";
}

/** Collects check evidence tombstones for a published result version, keeping erasure over weaker causes. */
export function collectEvidenceTombstones(
  rows: readonly OutlineObject[],
  testedVersion: number | undefined,
  previous?: ReadonlyMap<string, EvidenceTombstoneNotice>,
): Map<string, EvidenceTombstoneNotice> {
  const notices = new Map(previous);
  if (testedVersion === undefined) return notices;
  for (const row of rows) {
    if (
      row.kind !== "verification" ||
      row.result_version !== testedVersion ||
      !row.record.evidence_tombstone
    ) {
      continue;
    }
    const key = checkKey(row.result_version, row.record.key);
    const next: EvidenceTombstoneNotice = {
      tombstone: row.record.evidence_tombstone,
      fileKey: row.record.evidence_file_key,
    };
    const existing = notices.get(key);
    if (existing && isErasedNotice(existing) && !isErasedNotice(next)) {
      continue;
    }
    notices.set(key, next);
  }
  return notices;
}

/** Returns the published result version confirmed to back `detail.result`, or undefined when a draft may exist. */
export function confirmedPublishedVersion(
  detail: TaskDetail,
  index: Outline | null,
  task: TaskDetail,
): number | undefined {
  // `detail.result` may hold a version-0 draft when `detail.state` is not `done`.
  // Failed and canceled tasks fall back to `result_version` only when the header confirms no draft.
  const confirmed =
    detail.result_version > 0 &&
    detail.attempt === task.attempt &&
    ((detail.state === "done" &&
      task.state === "done" &&
      !index?.header?.draft) ||
      ((detail.state === "failed" || detail.state === "canceled") &&
        detail.state === task.state &&
        index?.header?.draft === null));
  return confirmed ? detail.result_version : undefined;
}

/** Applies tombstones from loaded outline verification records to published checks. */
function mergedVerified(
  verified: NonNullable<TaskDetail["result"]>["verified"],
  notices: ReadonlyMap<string, EvidenceTombstoneNotice>,
  testedVersion: number | undefined,
) {
  if (testedVersion === undefined || notices.size === 0) return verified;
  return verified.map((item) => {
    const fresh = notices.get(checkKey(testedVersion, item.key));
    if (!fresh) return item;
    return {
      ...item,
      evidence_file_key: fresh.fileKey ?? item.evidence_file_key,
      evidence_tombstone: fresh.tombstone,
    };
  });
}

function savedDeliverableVersions(
  result: TaskDetail["result"],
): Map<string, number> {
  return new Map(
    (result?.deliverables ?? []).flatMap((item) =>
      !("tombstone" in item) && item.version !== undefined
        ? [[item.id, item.version] as const, [item.key, item.version] as const]
        : [],
    ),
  );
}

/** What each check says, by result version and item. */
function checkTitles(
  task: TaskDetail,
  rows: readonly OutlineObject[],
  testedVersion: number | undefined,
) {
  return new Map([
    ...(testedVersion !== undefined
      ? (task.result?.verified ?? []).map(
          ({ key, what }) => [checkKey(testedVersion, key), what] as const,
        )
      : []),
    ...rows.flatMap((row) =>
      row.kind === "verification"
        ? [
            [
              checkKey(row.result_version, row.record.key),
              row.record.what,
            ] as const,
          ]
        : [],
    ),
  ]);
}

export interface OpenChapter {
  number: number | undefined;
  body: Outline | null;
  state?: TaskLiveChapter["state"];
}

function sceneChapters(
  t: Translate,
  reader: string,
  index: Outline | null,
  open: OpenChapter,
  agent: Named,
  clock: TaskClock,
  chapterHref: (chapter: number) => string | undefined,
  task: TaskDetail,
  testedVersion: number | undefined,
  requestHref: (key: string) => string | undefined,
): TaskLiveChapter[] {
  const body = open.body;
  const headings = new Map(
    [...(index?.chapters ?? []), ...(body?.chapters ?? [])].map((chapter) => [
      chapter.number,
      chapter,
    ]),
  );
  // The open chapter is read whole; the index may hold only some of its records.
  const rows = Map.groupBy(
    [
      ...(index?.objects ?? []).filter(
        ({ chapter }) => !body || chapter !== open.number,
      ),
      ...(body?.objects ?? []),
    ],
    (row) => row.chapter,
  );
  const checks = checkTitles(task, [...rows.values()].flat(), testedVersion);
  const chapters = [...headings.values()]
    .sort((a, b) => a.number - b.number)
    .map((chapter): TaskLiveChapter => {
      const own = rows.get(chapter.number) ?? [];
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
        records: own.flatMap(
          (row) =>
            record(
              t,
              reader,
              row,
              agent,
              clock,
              checks,
              testedVersion,
              requestHref,
            ) ?? [],
        ),
        notes: own.flatMap((row) =>
          row.kind === "open_note" ? [row.record.text] : [],
        ),
        state: chapter.number === open.number ? open.state : undefined,
      };
    });
  const latest = index?.header?.latest_chapter;
  if (!latest || headings.has(latest)) return chapters;
  // Paging oldest first can leave the latest row unloaded; the header stands in.
  const { headline, at } = task.latest_checkpoint ?? {};
  return [
    ...chapters,
    {
      id: String(latest),
      title: headline ?? t("web.tasks.taskPage.liveStarting"),
      time: at ? moment(at, clock) : "",
      href: chapterHref(latest),
      records: [],
      notes: [],
      state: latest === open.number ? open.state : undefined,
    },
  ];
}

function questions(
  t: Translate,
  reader: string,
  task: TaskDetail,
  requests: readonly OutlineRequest[],
  agent: Named,
  clock: TaskClock,
  taskHref: string,
): TaskLiveQuestion[] {
  return requests.map((request) => {
    const asker = requester(
      t,
      reader,
      request,
      agent,
      t("web.tasks.taskPage.formerMember"),
    );
    const words = request.words;
    const title = requestWording(request, t);
    return {
      id: request.id,
      version: boundVersion(request),
      taskId: task.task_id,
      spaceId: task.space.id,
      title,
      short: title,
      asker: asker.name,
      askerHarness: asker.harness,
      answerer:
        request.waits_on?.name ?? t("web.tasks.taskPage.notAssignedYet"),
      answererId: request.waits_on?.id,
      age: age(request.created_at, clock),
      why: (words && "why" in words ? words.why : undefined) ?? "",
      meanwhile: words?.meanwhile ?? "",
      fallback:
        words && "if_no_answer" in words ? words.if_no_answer?.text : undefined,
      chat: false,
      reviewHref: isReview(request) ? taskHref : undefined,
      options: words && "options" in words ? words.options : [],
    };
  });
}

/** The agents the page names; the view draws each as a tile, anyone else as a person. */
export function namedAgents(
  t: Translate,
  reader: string,
  task: TaskDetail,
  index: Outline | null,
  body: Outline | null,
) {
  const tasks = [task, ...(index?.header?.children ?? [])];
  const rows = [index, body].flatMap((outline) => outline?.objects ?? []);
  const asks = [
    ...(index?.header?.waits ?? []),
    ...rows.flatMap((row) => (row.kind === "request" ? [row.record] : [])),
  ];
  type Agent = ReturnType<typeof taskAgent>;
  const agents = [
    ...tasks.map(taskAgent),
    ...asks.flatMap(({ asker }) => (asker?.kind === "agent" ? [asker] : [])),
    ...rows.flatMap<Pick<Agent, "name" | "sponsor">>((row) => {
      switch (row.kind) {
        case "result":
        case "file":
        case "link_status":
          return [
            { name: row.record.agent_name, sponsor: row.record.agent_sponsor },
          ];
        case "verification_outcome": {
          const { kind, name, sponsor } = row.record.by;
          return kind === "agent" ? [{ name, sponsor }] : [];
        }
        default:
          return [];
      }
    }),
  ];
  return Object.fromEntries(
    agents.flatMap(({ name, sponsor }) => {
      if (!name) return [];
      const label = agentName(t, name, sponsor, reader);
      return [[label, { name: label, bareName: name, tint: 1 as const }]];
    }),
  );
}

/** A result's review is decided on the task, not in the live view. */
export function isReview({ words }: OutlineRequest) {
  return Boolean(words && "version" in words);
}

export function boundVersion({ decisions }: OutlineRequest) {
  const version = decisions[0]?.bound.version;
  return typeof version === "number" ? version : undefined;
}

function children(
  t: Translate,
  reader: string,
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
          : child.state === "canceled"
            ? "Canceled"
            : child.state === "planned"
              ? "Planned"
              : child.state === "done"
                ? "Done"
                : "Working",
    chapter: String(planned.get(child.task_id) ?? ""),
    ...actorOf(liveAgent(t, child, reader)),
    waitingOn: child.waiting_request?.waits_on?.name,
    href: taskHref(child.key),
  }));
}

function proposal(
  t: Translate,
  task: TaskDetail,
  index: Outline | null,
  href: string,
  requestHref: (key: string) => string | undefined,
): TaskLiveScene["proposal"] {
  const request = index?.header?.proposals?.[0];
  const words = request?.words;
  const first = words && "proposals" in words ? words.proposals[0] : undefined;
  if (!request || !first || !("target" in first)) return undefined;
  return {
    id: request.id,
    taskId: task.task_id,
    spaceId: task.space.id,
    title: t("web.tasks.taskPage.liveProposalTitle"),
    target: first.target.key,
    effect: first.difference.join(" "),
    approver: request.waits_on?.name ?? t("web.tasks.taskPage.notAssignedYet"),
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
    .sort(
      (a, b) => rank(a) - rank(b) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0),
    )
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
  t,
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
  retainedNotices,
}: {
  t: Translate;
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
  retainedNotices?: ReadonlyMap<string, EvidenceTombstoneNotice>;
}): TaskLiveScene {
  const task = liveTask(detail, index);
  const testedVersion = confirmedPublishedVersion(detail, index, task);
  const agent = liveAgent(t, task, reader);
  const chapters = sceneChapters(
    t,
    reader,
    index,
    open,
    agent,
    clock,
    chapterHref,
    task,
    testedVersion,
    requestHref,
  );
  const waits = index?.header?.waits ?? [];
  const terminal =
    task.state === "done" ||
    task.state === "failed" ||
    task.state === "canceled"
      ? task.state
      : undefined;
  const end = terminal && task.ended_at ? Date.parse(task.ended_at) : clock.now;
  const latest = index?.header?.latest_chapter;
  const latestAt = index?.chapters.find(({ number }) => number === latest)?.at;
  const loadedRows = [...(index?.objects ?? []), ...(open.body?.objects ?? [])];
  const steps = loadedRows
    .filter((row) => row.kind === "checkpoint")
    .find((row) => row.chapter === latest)?.record.steps;
  const verdict = standingVerdict(
    task.verdicts,
    task.result_version,
    task.review,
  );
  return {
    id: task.task_id,
    spaceId: task.space.id,
    key: task.key,
    title: task.title,
    href: taskHref,
    liveHref,
    status: status(task),
    agent: agent.name,
    harness: agent.harness,
    sponsor: task.person,
    personIsAgentSponsor: taskAgent(task).sponsor?.id === task.person_id,
    viewer: task.person_id === reader ? task.person : "",
    goal: task.goal
      ? `${task.goal.key} · ${task.goal.title}`
      : t("web.tasks.list.unfiled"),
    goalHref: "",
    elapsed:
      task.started_at && task.state !== "planned"
        ? elapsed(task.started_at, end, clock.locale)
        : "",
    started: task.started_at ? moment(task.started_at, clock) : "",
    updated: t("web.tasks.taskReview.ageAgo", {
      age: age(task.last_activity_at, clock),
    }),
    liveAge: age(latestAt ?? task.last_activity_at, clock),
    attempt: task.attempt,
    version: task.result_version || undefined,
    steps: steps ? { done: steps.done, total: steps.of } : undefined,
    tested: task.result
      ? (() => {
          const notices = collectEvidenceTombstones(
            loadedRows,
            testedVersion,
            retainedNotices,
          );
          const versions = savedDeliverableVersions(task.result);
          return projectTested(
            t,
            reader,
            mergedVerified(task.result.verified, notices, testedVersion),
            agent.name,
            clock,
            agent.harness,
          ).map((item) => {
            const evidenceVersion =
              (item.evidenceFileKey
                ? versions.get(item.evidenceFileKey)
                : undefined) ??
              (item.evidence ? versions.get(item.evidence) : undefined);
            return evidenceVersion === undefined
              ? item
              : { ...item, evidenceVersion };
          });
        })()
      : [],
    chapters,
    files: shelfFiles(index?.header?.files ?? [], loadedRows, {
      task,
      clock,
      download,
      fileHref,
    }),
    requests: questions(t, reader, task, waits, agent, clock, taskHref),
    children: children(t, reader, task, index, open, childHref),
    canSuggest: false,
    canReview: false,
    proposal: proposal(t, task, index, knowledgeHref, requestHref),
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
    beforeFirst: (latest ?? chapters.length) <= 1,
  };
}

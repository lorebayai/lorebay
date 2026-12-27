import { z } from "zod";

import {
  outlineReaderHeader,
  taskOutline,
  taskPresence,
} from "../api/outlines";
import { isUnansweredStatus } from "../shell/action-result";
import { defaultWebSettings } from "../web-settings";

export type Outline = z.output<typeof taskOutline>;
type RecordRow = Outline["objects"][number];
export type Person = z.output<typeof taskPresence>["people"][number];
export type Order = "newest" | "oldest";

export type LiveOutlinePage = {
  reader: string;
  namespaceId: string;
  namespace: string;
  spaceId: string;
  space: string;
  task: string;
  key: string;
  index: Outline;
  chapter?: Outline;
  selected?: number;
  order?: Order;
};

type Content = "none" | "changes" | "all";
type Drawn = { index: Outline | null; body: Outline | null };

export type Work = {
  access: boolean;
  content: Content;
  chapter: boolean;
  more: boolean;
};

export const idleWork: Work = {
  access: false,
  content: "none",
  chapter: false,
  more: false,
};

const contentRank = { none: 0, changes: 1, all: 2 } as const;

export function combineWork(before: Work, extra: Partial<Work>): Work {
  const content = extra.content ?? "none";
  return {
    access: before.access || (extra.access ?? false),
    content:
      contentRank[content] > contentRank[before.content]
        ? content
        : before.content,
    chapter: before.chapter || (extra.chapter ?? false),
    more: before.more || (extra.more ?? false),
  };
}

export class OutlineFailure extends Error {
  constructor(
    readonly field: string | undefined,
    readonly refused = false,
    readonly unanswered = false,
  ) {
    super("Couldn't read the task outline.");
  }
}

const fieldError = z.object({ field: z.string() });

export function recordKey({ kind, id, result_version, item_key }: RecordRow) {
  return JSON.stringify([kind, id, result_version, item_key]);
}

function replaceBy<Row>(
  before: readonly Row[],
  after: readonly Row[],
  key: (row: Row) => string | number,
) {
  return [
    ...new Map([...before, ...after].map((row) => [key(row), row])).values(),
  ];
}

const recordKindRank: Record<RecordRow["kind"], number> = {
  checkpoint: 1,
  request: 2,
  request_link: 2,
  child: 3,
  outcome: 4,
  decision: 5,
  result: 6,
  verdict: 7,
  verification: 8,
  verification_outcome: 9,
  file: 10,
  link_status: 11,
  open_note: 12,
};

function merge(
  before: Outline,
  after: Outline,
  order: Order,
  source: "page" | "changes" = "page",
): Outline {
  const direction = order === "newest" ? -1 : 1;
  // Continuation pages already follow the loaded rows, even in newest order.
  const known =
    source === "changes" && order === "newest"
      ? new Set(before.objects.map(recordKey))
      : undefined;
  return {
    ...after,
    header:
      before.header || after.header
        ? { ...before.header, ...after.header }
        : undefined,
    chapters: replaceBy(
      before.chapters,
      after.chapters,
      ({ number }) => number,
    ).sort((a, b) => direction * (a.number - b.number)),
    objects: replaceBy(before.objects, after.objects, recordKey).sort(
      (a, b) => {
        const position =
          direction * (a.chapter - b.chapter) ||
          recordKindRank[a.kind] - recordKindRank[b.kind] ||
          direction * (Date.parse(a.at) - Date.parse(b.at));
        if (position) return position;
        // Child rows expose a public ID. The server breaks time ties with a stored UUID.
        if (a.kind === "child") {
          return known
            ? Number(known.has(recordKey(a))) - Number(known.has(recordKey(b)))
            : 0;
        }
        return direction * (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
      },
    ),
  };
}

function applyChanges(
  index: Outline,
  body: Outline | null,
  changes: Outline,
  order: Order,
) {
  const chapter = body?.chapters[0]?.number;
  const updated = body && merge(body, changes, order, "changes");
  return {
    index: {
      ...merge(index, changes, order, "changes"),
      next_cursor: index.next_cursor,
    },
    body: updated && {
      ...updated,
      header: undefined,
      chapters: updated.chapters.filter(({ number }) => number === chapter),
      objects: updated.objects.filter((row) => row.chapter === chapter),
      next_cursor: null,
    },
  };
}

/** The new latest chapter, when everything in it arrived with the changes. */
function followed(next: Drawn, selected: number | undefined) {
  const { index } = next;
  const latest = index?.header?.latest_chapter ?? undefined;
  if (!index || latest === undefined || latest === selected) return;
  const body = {
    ...index,
    header: undefined,
    next_cursor: null,
    chapters: index.chapters.filter(({ number }) => number === latest),
    objects: index.objects.filter(({ chapter }) => chapter === latest),
  };
  return body.chapters.length && complete(body)
    ? { body, selected: latest }
    : undefined;
}

function complete(body: Outline | null) {
  return (
    body === null ||
    body.chapters[0]?.count ===
      body.objects.filter(({ kind }) => kind !== "checkpoint").length
  );
}

function visibleRecordKey(row: RecordRow) {
  switch (row.kind) {
    case "file":
    case "link_status":
      return JSON.stringify(["file", row.record.id, row.record.version]);
    case "child":
      return JSON.stringify(["child", row.record.task_id]);
    case "request":
    case "outcome":
      return JSON.stringify(["request", row.record.id]);
    case "request_link":
      return JSON.stringify(["request_link", row.record]);
    default:
      return recordKey(row);
  }
}

function visibleRecords({ index, body }: Drawn) {
  const header = index?.header;
  return [
    ...(header?.files ?? []).map(({ id, version }) =>
      JSON.stringify(["file", id, version]),
    ),
    ...(header?.children ?? []).map(({ task_id }) =>
      JSON.stringify(["child", task_id]),
    ),
    ...[...(header?.waits ?? []), ...(header?.proposals ?? [])].map(({ id }) =>
      JSON.stringify(["request", id]),
    ),
    ...(header?.request_links ?? []).map((key) =>
      JSON.stringify(["request_link", key]),
    ),
    ...[...(index?.objects ?? []), ...(body?.objects ?? [])]
      .filter(({ kind }) => kind !== "checkpoint")
      .map(visibleRecordKey),
  ];
}

export function arrivalCount(
  before: Drawn,
  index: Outline,
  changes: Outline | null,
) {
  if (!before.index) return 0;
  const previous = before.index.header?.latest_chapter ?? 0;
  const chapters = Math.max(
    0,
    (index.header?.latest_chapter ?? previous) - previous,
  );
  const known = new Set(
    [...before.index.objects, ...(before.body?.objects ?? [])].map(recordKey),
  );
  const records = (changes?.objects ?? []).filter(
    (row) => row.kind !== "checkpoint" && !known.has(recordKey(row)),
  );
  return chapters + new Set(records.map(recordKey)).size;
}

export function outlineClient(
  page: LiveOutlinePage,
  base: string,
  rows: number = defaultWebSettings.lists.rows,
) {
  async function read(
    route: "outlines" | "presence",
    fields: Record<string, string>,
    signal: AbortSignal,
  ) {
    const url = new URL(`${base}/web/${route}`);
    url.search = new URLSearchParams({
      namespace: page.namespaceId,
      space: page.spaceId,
      task: page.task,
      ...fields,
    }).toString();
    const response = await fetch(url, {
      signal,
      headers: { [outlineReaderHeader]: page.reader },
    });
    if (response.ok) return response.json() as Promise<unknown>;
    const error =
      response.status === 422
        ? fieldError.safeParse(await response.json())
        : undefined;
    throw new OutlineFailure(
      error?.data?.field,
      response.status === 401 || response.status === 404,
      isUnansweredStatus(response.status),
    );
  }

  async function get(fields: Record<string, string>, signal: AbortSignal) {
    const answer = taskOutline.parse(await read("outlines", fields, signal));
    signal.throwIfAborted();
    if (answer.task_id !== page.task || answer.key !== page.key)
      throw new OutlineFailure(undefined, true);
    return answer;
  }

  async function walk(
    order: Order,
    fields: Record<string, string>,
    signal: AbortSignal,
    pages = Infinity,
  ) {
    const args = { order, limit: String(rows), ...fields };
    let answer = await get(args, signal);
    const seen = new Set<string>();
    for (
      let loaded = 1;
      loaded < pages && answer.next_cursor !== null;
      loaded++
    ) {
      const cursor = answer.next_cursor;
      if (seen.has(cursor)) throw new OutlineFailure("cursor");
      seen.add(cursor);
      const next = await get({ ...args, cursor }, signal);
      if (answer.revision !== next.revision) throw new OutlineFailure("cursor");
      answer = merge(answer, next, order);
    }
    return answer;
  }

  async function chapter(
    number: number | undefined,
    order: Order,
    signal: AbortSignal,
  ) {
    if (number === undefined) return null;
    try {
      return await walk(order, { chapter: String(number) }, signal);
    } catch (error) {
      if (error instanceof OutlineFailure && error.field === "chapter")
        return null;
      throw error;
    }
  }

  async function reconcile(
    before: Drawn & { selected?: number },
    work: Omit<Work, "access">,
    order: Order,
    pages: number,
    receipt: boolean,
    signal: AbortSignal,
    reset: () => void,
    follow: boolean,
  ): Promise<
    Drawn & { index: Outline; selected?: number; changes: Outline | null }
  > {
    const { index, body } = before;
    let { selected } = before;
    let changes: Outline | null = null;
    try {
      if (index && work.chapter && work.content !== "all" && !work.more) {
        const opened = await chapter(selected, order, signal);
        changes = await walk(order, { since: index.revision }, signal);
        const next = applyChanges(index, opened, changes, order);
        if (complete(next.body)) return { ...next, selected, changes };
      }
      const incremental =
        index &&
        work.content !== "all" &&
        !work.chapter &&
        (!body || body.revision === index.revision);
      if (incremental || (index && receipt)) {
        const cursor = work.more && incremental ? index.next_cursor : null;
        const extra = cursor
          ? await walk(order, { cursor }, signal, 1).catch((error: unknown) => {
              if (error instanceof OutlineFailure && error.field === "cursor")
                return null;
              throw error;
            })
          : null;
        changes = await walk(order, { since: index.revision }, signal);
        if (incremental && (!cursor || extra?.revision === index.revision)) {
          const next = applyChanges(
            extra ? merge(index, extra, order) : index,
            body,
            changes,
            order,
          );
          const latest = next.index.header?.latest_chapter ?? undefined;
          if (follow && latest !== selected) {
            const moved = followed(next, selected);
            if (moved) return { ...next, ...moved, changes };
            selected = latest;
          } else if (complete(next.body)) return { ...next, selected, changes };
        }
      }
    } catch (error) {
      if (
        !(error instanceof OutlineFailure) ||
        (error.field !== "since" && error.field !== "cursor")
      )
        throw error;
      if (error.field === "since") reset();
    }

    async function readSnapshot() {
      const fresh = await walk(order, {}, signal, pages);
      if (follow) selected = fresh.header?.latest_chapter ?? selected;
      const opened = await chapter(selected, order, signal);
      if (!opened) return { index: fresh, body: null, selected, changes };
      // Separate reads issue separate revision tokens. An incremental read aligns both to one snapshot.
      const aligned = await walk(order, { since: fresh.revision }, signal);
      const next = applyChanges(fresh, opened, aligned, order);
      if (!complete(next.body)) throw new OutlineFailure("chapter");
      return { ...next, selected, changes };
    }

    try {
      return await readSnapshot();
    } catch (error) {
      if (!(error instanceof OutlineFailure) || error.field !== "since")
        throw error;
      // Archiving can invalidate the revision between two authorized reads.
      reset();
      return readSnapshot();
    }
  }

  return {
    reconcile,
    async chapter(
      number: number | undefined,
      order: Order,
      signal: AbortSignal,
    ) {
      const body = await chapter(number, order, signal);
      if (!complete(body)) throw new OutlineFailure("chapter");
      return body;
    },
    async check(before: Drawn, order: Order, signal: AbortSignal) {
      const index = await walk(order, {}, signal);
      const present = new Set(visibleRecords({ index, body: null }));
      if (visibleRecords(before).some((key) => !present.has(key)))
        throw new OutlineFailure(undefined, true);
    },
    people: async (signal: AbortSignal) =>
      taskPresence.parse(await read("presence", {}, signal)),
  };
}

export function requestDeadline(
  index: Outline | null,
  received: WeakMap<object, number>,
  now: number,
) {
  const localTime = Date.now();
  const requests = [
    ...(index?.header?.waits ?? []),
    ...(index?.header?.proposals ?? []),
  ];
  const deadlines = requests.flatMap(({ due, hold, words }) => {
    const times = [
      due,
      words && "if_no_answer" in words ? words.if_no_answer?.by : undefined,
    ].map((date) => (date ? now + Date.parse(date) - localTime : 0));
    if (hold?.state === "held") {
      const at = received.get(hold) ?? now;
      received.set(hold, at);
      times.push(at + Date.parse(hold.deadline) - Date.parse(hold.server_time));
    }
    return times.filter((time) => time > now);
  });
  return Math.min(...deadlines);
}

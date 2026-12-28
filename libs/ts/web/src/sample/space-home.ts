import { routePath } from "../routes";
import { pinNoticeKey } from "./story-pins";
import type { PinnedProps, UnavailablePin } from "@lorebay/ui/pinned";
import { world } from "@lorebay/ui/story-data";
import { projectStoryPinRecords } from "./story-pin-projection";
import { pinMutation, storyPinReader } from "./story-pin-controls";
import type { Activity } from "../views/catch-up/notifications/inbox/activity";
import type { HomePageViewProps } from "../views/home/home-page/home-page-view";
import type {
  HomeSecondaryData,
  ResultCard,
} from "../views/home/home-page/secondary";
import type { TaskStatus } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { contributors, homeWidgets } from "./home";
import { projectSpaceStream } from "./space-stream";
import {
  projectSpaceTask,
  mayReadSpace,
  spaceTaskAt,
  type StorySession,
} from "./space-story-route";
import type { TaskAuthority } from "./space-tasks";
import {
  cardChanges,
  cards,
  changeId,
  kinds,
  visibleCard,
  type StreamCard,
} from "./spaces-shared";

type Frame = Pick<NonNullable<HomePageViewProps["frame"]>, "spaces">;
const resultStatus: Partial<Record<TaskStatus, ResultCard["state"]>> = {
  "to review": "to-review",
  accepted: "accepted",
  delivered: "delivered",
  declined: "declined",
  returned: "returned",
};

const activityKinds: Readonly<
  Record<string, Pick<Activity, "group" | "kind">>
> = {
  "Goal updates": { group: "Goals", kind: "Goal" },
  Results: { group: "Results and tasks", kind: "Result" },
  Requests: { group: "Requests", kind: "Reply" },
  Knowledge: { group: "Results and tasks", kind: "Knowledge" },
  "Member and work changes": { group: "People and spaces", kind: "Task" },
};

function minutesAgo(card: StreamCard) {
  const amount = /^(\d+) (min|h) ago$/u.exec(card.time);
  if (amount) return Number(amount[1]) * (amount[2] === "h" ? 60 : 1);
  const clock = /^(\d+):(\d+) (AM|PM)$/u.exec(card.time);
  if (!clock) return 0;
  const day =
    card.date === "Yesterday"
      ? 24
      : (25 - Number(card.date.split(" ")[1])) * 24;
  const hours = (Number(clock[1]) % 12) + (clock[3] === "PM" ? 12 : 0);
  return (day + 12 - hours) * 60 - Number(clock[2]);
}

export function emptyHomeWidgets(readerId: string): HomeSecondaryData {
  return {
    today: homeWidgets.today,
    asOf: homeWidgets.asOf,
    allGoals: [],
    galleryRequests: [],
    latestResults: [],
    askedByYou: [],
    feed: [],
    live: [],
    spend: [],
    done: { today: homeWidgets.done.today, weeks: [], goals: [] },
    accepted: [],
    knowledge: { reader: { id: readerId }, batches: [] },
    pinned: { pins: [] },
    tools: [],
    inaccessible: [],
  };
}

export function currentHomeRecords(
  session: StorySession,
  reader: TaskAuthority,
  readerId: string,
  frame: Frame,
  queue: HomePageViewProps["queue"],
  namespace: string,
  pinAuthority: (space: string) => TaskAuthority | undefined,
) {
  if (namespace !== world.org.slug)
    return {
      changes: [],
      spaces: frame.spaces,
      widgets: emptyHomeWidgets(readerId),
    };
  const spaces = new Set(
    frame.spaces
      .filter(({ id }) => mayReadSpace(session, id, readerId))
      .map(({ id }) => id),
  );
  const pinReader = storyPinReader(readerId, reader.name, namespace);
  const destination = { kind: "home", reader: pinReader } as const;
  const savedPins = session.pins.pins(destination);
  const pinned: Pick<PinnedProps, "pins" | "onUnpin"> = {
    pins: savedPins.map((pin) => {
      const space = frame.spaces.find(({ id }) => id === pin.space);
      const authority = space && pinAuthority(space.id);
      const current =
        space &&
        authority &&
        projectStoryPinRecords(session, space, readerId, authority, [pin])[0]
          ?.tile;
      const id = pinNoticeKey(destination, pin);
      if (current) return { ...current, id };
      return {
        id,
        space: { id: pin.space, name: space ? space.name : pin.space },
        kind: pin.kind,
        title: pin.title,
        access: "unavailable",
      } satisfies UnavailablePin;
    }),
    onUnpin: ({ id }) => {
      const pin = savedPins.find(
        (item) => pinNoticeKey(destination, item) === id,
      );
      if (!pin) return false;
      const mutate = pinMutation(session.pins, destination, pin, pinReader);
      if (mutate(false) === false) return false;
      return () => mutate(true, "undo");
    },
  };
  const stream = cards.flatMap((card) => {
    if (card.pending || !spaces.has(card.space)) return [];
    const visible = visibleCard(
      projectSpaceStream(card, session, reader.name),
      session.mute,
    );
    return visible ? [visible] : [];
  });
  const entries = stream.flatMap((card) =>
    cardChanges(card).map((change) => ({
      card,
      change,
      id: changeId(card, change),
      unseen: !card.seen && !session.seen.includes(changeId(card, change)),
    })),
  );
  const changes = frame.spaces.flatMap(({ id }) => {
    const unseen = entries.filter(
      (entry) => entry.card.space === id && entry.unseen,
    );
    if (!unseen.length) return [];
    return [
      {
        space: id,
        parts: kinds.map(
          (kind) => unseen.filter(({ change }) => change.kind === kind).length,
        ),
        people: [...new Set(unseen.map(({ change }) => change.author))].map(
          (name) => contributors[name] ?? { name },
        ),
      },
    ];
  });
  const catalog =
    session.catalog &&
    Object.values(session.catalog.versions).map(({ record }) => record);
  const pending = queue.pending ?? new Set(queue.requests.map(({ id }) => id));
  const latestResults = homeWidgets.latestResults.flatMap(
    (record): ResultCard[] => {
      if (!spaces.has(record.spaceId)) return [];
      const href = routePath("task", {
        namespace: "rowanfield",
        space: record.spaceId,
        key: record.id,
      });
      const current = spaceTaskAt(href, reader, catalog)?.task;
      if (!current) return [record];
      const task = projectSpaceTask(session, current, reader);
      const state = resultStatus[task.status];
      if (!state) return [];
      const space = frame.spaces.find(({ id }) => id === record.spaceId);
      const taskHref = space ? space.href + "/tasks/" + task.key : href;
      return [
        {
          ...record,
          state,
          href:
            task.version === undefined
              ? taskHref
              : taskHref + "?view=review&v=" + String(task.version),
          reviewer: task.version !== undefined && task.mayReview,
        },
      ];
    },
  );
  const accepted = homeWidgets.accepted.filter(
    (record) => record.space && spaces.has(record.space),
  );
  if (
    homeWidgets.decidedResult &&
    latestResults.some(
      ({ id, state }) =>
        id === homeWidgets.reviewedResultId && state === "accepted",
    )
  )
    accepted.unshift(homeWidgets.decidedResult);

  const widgets: HomeSecondaryData = {
    ...homeWidgets,
    pinned,
    galleryRequests: queue.requests,
    latestResults,
    decidedResult: undefined,
    accepted,
    askedByYou: homeWidgets.askedByYou.filter(
      ({ request }) =>
        spaces.has(request.target.spaceId) && pending.has(request.id),
    ),
    feed: entries.map(({ card, change, id, unseen }) => ({
      kind: activityKinds[change.kind]?.kind ?? "Task",
      group: activityKinds[change.kind]?.group ?? "Results and tasks",
      id,
      space: card.space,
      actor: change.author,
      by: change.person ? undefined : change.author,
      verb: change.status ?? "",
      object: change.text,
      note: change.status ?? change.kind,
      minutes: minutesAgo(card),
      href: card.href,
      unread: unseen,
    })),
    live: homeWidgets.live
      .filter(({ spaceId }) => spaces.has(spaceId))
      .map((record) => {
        const request =
          record.requestId &&
          queue.requests.find(
            ({ id }) => id === record.requestId && pending.has(id),
          );
        return request
          ? record
          : {
              ...record,
              requestId: undefined,
              href: record.href.split("?")[0] ?? record.href,
            };
      }),
    knowledge: {
      ...homeWidgets.knowledge,
      batches: homeWidgets.knowledge.batches.filter(
        ({ requestId, space }) =>
          spaces.has(space.id) && (!requestId || pending.has(requestId)),
      ),
    },
  };
  return {
    changes,
    widgets,
    spaces: frame.spaces.map((space) => ({
      ...space,
      changed: changes.some(({ space: id }) => id === space.id),
    })),
  };
}

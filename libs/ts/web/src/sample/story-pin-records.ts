import { matchRoute, routePath } from "../routes";
import type {
  FileCopy,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import type { LinkCardRecord } from "../views/spaces/files/link-card/link-card-view";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Entry } from "../views/spaces/knowledge/library/model";
import type { Scene as GoalScene } from "../views/spaces/outlines/goal-live-view/records";
import type { TaskLiveScene } from "../views/spaces/outlines/task-live-view/model";
import { File } from "lucide-react";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { world } from "@lorebay/ui/story-data";
import type { PinRecord } from "./story-pins";

type Tile = Extract<PinnedRecord, { access: "open" }>;

function tileSpace(href: string, space?: string) {
  const path = href.split(/[?#]/u)[0] ?? href;
  const id = space ?? path.split("/")[2] ?? "crew";
  return {
    id,
    name: world.spaces.find((space) => space.id === id)?.name ?? id,
  };
}

function record(tile: Tile, version?: number): PinRecord {
  return {
    space: tile.space?.id ?? "crew",
    id: tile.id,
    kind: tile.kind,
    title: tile.title,
    version,
    tile,
  };
}

export function goalPin(
  goal: Pick<
    GoalListGoal,
    "href" | "key" | "title" | "health" | "finished" | "checks"
  >,
  spaceId: string,
) {
  const space = tileSpace(goal.href, spaceId);
  const health = {
    "Off track": "off",
    "At risk": "risk",
    "Update missing": "missing",
    "On track": "on",
    "Blocked goal": "blocked",
    Proposed: "proposed",
  } as const;
  return record({
    id: goal.key,
    title: goal.title,
    kind: "goal",
    href: goal.href,
    space,
    access: "open",
    state:
      goal.finished === "Achieved"
        ? "achieved"
        : goal.finished === "Dropped"
          ? "dropped"
          : goal.health
            ? health[goal.health]
            : (world.goals.find(
                ({ key, space: id }) => key === goal.key && id === space.id,
              )?.state ?? "new"),
    checks: goal.checks.map(({ id, title, state }) => ({
      key: id,
      text: title,
      state: state === "claimed" ? "says" : state,
    })),
  });
}

export function knowledgePin(entry: Entry, href: string, spaceId: string) {
  const provenance = entry.writtenBy ?? entry.approver;
  const by = provenance && {
    ...provenance,
    kind: provenance.harness ? ("agent" as const) : ("person" as const),
  };
  return record({
    id: entry.id,
    kind: "entry",
    title: entry.name,
    href,
    space: tileSpace(href, spaceId),
    access: "open",
    summary:
      by?.name && by.date
        ? {
            state: entry.proposed
              ? "draft"
              : entry.waitingChanges
                ? "to-review"
                : entry.flag
                  ? "stale"
                  : "current",
            by,
            updated: by.date,
          }
        : undefined,
  });
}

export function goalLivePin(scene: GoalScene, spaceId?: string) {
  const href = scene.goalHref + "/live";
  return record({
    id:
      "/goals/" +
      (scene.key ?? scene.goalHref.split("/").at(-1) ?? scene.id) +
      "/live",
    kind: "live-view",
    title: scene.goal + " live view",
    href,
    space: tileSpace(scene.goalHref, spaceId),
    access: "open",
    state: scene.ended ? "done" : scene.asks.length ? "waiting" : "working",
    by: { kind: "agent", name: scene.agent },
    summary: scene.why,
  });
}

export function taskLivePin(scene: TaskLiveScene, spaceId?: string) {
  return record({
    id: "/tasks/" + scene.key + "/live",
    kind: "live-view",
    title: scene.title + " live view",
    href: scene.liveHref.split(/[?#]/u)[0] ?? scene.liveHref,
    space: tileSpace(scene.href, spaceId),
    access: "open",
    state:
      scene.terminal ??
      (scene.status === "To review" || scene.status === "Waiting on a person"
        ? "waiting"
        : "working"),
    by: { kind: "agent", name: scene.agent },
    summary: scene.review?.headline ?? scene.reason ?? scene.status,
  });
}

export function physicalFilePin(
  file: FileViewRecord,
  copy: FileCopy,
  spaceId?: string,
) {
  const latest = Math.max(
    ...file.versions
      .filter(({ deleted }) => !deleted)
      .map(({ number }) => number),
  );
  const label = (number: number) => "v" + String(number);
  const href = (number: number) => file.href + "?v=" + String(number);
  return record(
    {
      id: file.id,
      title: file.title,
      kind: "file",
      href: href(copy.number),
      space: tileSpace(file.href, spaceId),
      access: "open",
      preview: copy.preview ?? {
        kind: "kind",
        icon: File,
        extension: file.kind,
        size: copy.size,
      },
      version: {
        label: label(copy.number),
        newer:
          latest > copy.number
            ? { label: label(latest), href: href(latest) }
            : undefined,
      },
    },
    copy.number,
  );
}

export function storyLinkHref(spaceHref: string, id: string) {
  const scope = matchRoute(spaceHref)?.params;
  return routePath("file", {
    namespace: scope?.namespace ?? world.org.slug,
    space: scope?.space ?? "crew",
    path: id,
  });
}

export function linkPin(
  link: LinkCardRecord,
  id: string,
  spaceHref: string,
  spaceId?: string,
) {
  return record({
    id,
    title: link.title,
    kind: "link",
    href: storyLinkHref(spaceHref, id),
    source: link.source,
    space: tileSpace(spaceHref, spaceId),
    access: "open",
  });
}

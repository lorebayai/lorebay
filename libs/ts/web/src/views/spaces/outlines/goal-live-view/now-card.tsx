"use client";

import {
  NowChapterCard,
  TaskRow,
  type NowCanvasLayout,
} from "@lorebay/ui/goal-live-road";
import { useActor } from "./actors";
import { openThing } from "./chapter-panel";
import type { Ask, Chapter, Thing } from "./records";
import type { LiveView, Open } from "./view-model";

const about = (ask: Ask, thing: Thing) =>
  ask.id === thing.requestId || ask.about.includes(thing.id);

export function StoryTask({
  thing,
  view,
  open,
  answeredDate,
  detail,
  outline,
  canvas,
}: {
  thing: Thing;
  view: LiveView;
  open: (target: Open) => void;
  answeredDate?: string;
  detail?: boolean;
  outline?: boolean;
  canvas?: NowCanvasLayout;
}) {
  const other = view.scene.otherAsks?.find((ask) => about(ask, thing));
  const actor = useActor(other?.waitsOn ?? "");
  const approver =
    other?.waitsOn && !view.receiptFor(other.id) ? actor : undefined;
  const outcome = !detail && view.scene.requestNotice ? thing.line : undefined;
  const linked = view.askFor(thing.id);
  const requestId = linked?.id ?? thing.requestId;
  const held = view.heldFor(requestId);
  const receipt = requestId ? view.receiptFor(requestId) : undefined;
  const figure = held ? held.answer.answer + " · Pending" : receipt?.answer;
  return (
    <TaskRow
      thing={thing}
      approver={approver}
      receipt={figure}
      outcome={outcome}
      answeredDate={answeredDate}
      detail={detail}
      outline={outline}
      canvas={canvas}
      onClick={() => {
        if (other) {
          open({ kind: "request", id: other.id });
        } else openThing(view, thing, open);
      }}
    />
  );
}

export function NowCard({
  view,
  chapter,
  open,
  rowsVisible = 3,
  outline,
  canvas,
}: {
  view: LiveView;
  chapter: Chapter;
  open: (target: Open) => void;
  rowsVisible?: number;
  outline?: boolean;
  canvas?: NowCanvasLayout;
}) {
  const things = chapter.things.filter((item) =>
    ["working", "waiting", "stopped"].includes(item.kind),
  );
  const max = Math.min(things.length, rowsVisible);
  const isWaiting = ({ kind, requestGroup }: Thing) =>
    kind === "waiting" || requestGroup === "waiting";
  const priorities = things.filter(
    (thing) => isWaiting(thing) || thing.kind === "stopped",
  );
  const rows =
    rowsVisible === 2
      ? [
          ...priorities,
          ...things.filter((thing) => !priorities.includes(thing)),
        ].slice(0, max)
      : things.slice(0, max);
  const ownerGroups = new Map<string, Thing[]>();
  const answered: Thing[] = [];
  const working: Thing[] = [];
  for (const thing of rows) {
    const ownAsk = view.scene.asks.find((ask) => about(ask, thing));
    const otherAsk = view.scene.otherAsks?.find(
      (ask) => about(ask, thing) && !view.receiptFor(ask.id),
    );
    const ask = ownAsk ?? otherAsk;
    if (
      thing.requestGroup === "answered" ||
      (isWaiting(thing) &&
        !ask &&
        thing.kind !== "waiting" &&
        !view.scene.requestNotice)
    ) {
      answered.push(thing);
      continue;
    }
    if (!isWaiting(thing)) {
      working.push(thing);
      continue;
    }
    const other = Boolean(otherAsk && !ownAsk);
    const title =
      view.scene.requestNotice ??
      (other ? "Waiting on someone else" : "Waiting on you");
    const group = ownerGroups.get(title);
    if (group) group.push(thing);
    else ownerGroups.set(title, [thing]);
  }
  const row = (thing: Thing) => (
    <StoryTask
      key={thing.id}
      thing={thing}
      view={view}
      open={open}
      answeredDate={thing.answeredDate}
      outline={outline}
      canvas={canvas}
    />
  );
  const groups = [...ownerGroups].map(([title, rows]) => ({
    title,
    rows: rows.map(row),
  }));
  if (answered.length)
    groups.push({ title: "Answered", rows: answered.map(row) });
  if (working.length)
    groups.push({
      title: view.scene.requestNotice ? "Last work" : "Under way",
      rows: working.map(row),
    });
  return (
    <NowChapterCard
      title={chapter.name}
      label={view.scene.reported}
      outline={outline}
      canvas={canvas}
      onOpen={() => {
        open({ kind: "chapter", id: chapter.id });
      }}
      groups={groups}
      more={
        things.length > max
          ? {
              count: things.length - max,
              open: () => {
                open({ kind: "work" });
              },
            }
          : undefined
      }
    >
      {view.standing && <p>{chapter.spend ?? "Spend not reported"}</p>}
    </NowChapterCard>
  );
}

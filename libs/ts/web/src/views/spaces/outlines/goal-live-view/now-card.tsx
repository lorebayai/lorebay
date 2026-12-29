"use client";

import { isolateText } from "../task-live-view/model";
import type { ReactNode } from "react";
import { paymentValues } from "./receipt-text";
import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  NowChapterCard,
  TaskRow,
  type NowCanvasLayout,
} from "@lorebay/ui/goal-live-road";
import { useActor } from "./actors";
import { openThing } from "./chapter-panel";
import type { Ask, Chapter, Thing } from "./records";
import type { LiveView, OpenGoalPanel } from "./view-model";
import local from "./layout.module.css";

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
  open: OpenGoalPanel;
  answeredDate?: string;
  detail?: boolean;
  outline?: boolean;
  canvas?: NowCanvasLayout;
}) {
  const t = useTranslations();
  const other = view.scene.otherAsks?.find((ask) => about(ask, thing));
  const actor = useActor(other?.waitsOn ?? "");
  const approver =
    other?.waitsOn && !view.receiptFor(other.id) ? actor : undefined;
  const outcome =
    !detail && view.scene.unavailableRequests ? thing.line : undefined;
  const linked = view.askFor(thing.id);
  const requestId = linked?.id ?? thing.requestId;
  const held = view.heldFor(requestId);
  const receipt = requestId ? view.receiptFor(requestId) : undefined;
  const figure = held
    ? t("web.goalOutlines.request.pending", {
        answer: isolateText(held.answer.answer),
      })
    : receipt?.payment
      ? t(
          "web.goalOutlines.request.paymentFigure",
          paymentValues(receipt.payment),
        )
      : receipt?.answer;
  const row = (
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
  return row;
}

export function NowCard({
  view,
  chapter,
  open,
  rowsVisible = 3,
  outline,
  canvas,
  bare,
}: {
  view: LiveView;
  chapter: Chapter;
  open: OpenGoalPanel;
  rowsVisible?: number;
  outline?: boolean;
  canvas?: NowCanvasLayout;
  bare?: boolean;
}) {
  const t = useTranslations();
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
  const ownerGroups = new Map<"notice" | "other" | "you", Thing[]>();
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
        !view.scene.unavailableRequests)
    ) {
      answered.push(thing);
      continue;
    }
    if (!isWaiting(thing)) {
      working.push(thing);
      continue;
    }
    const other = Boolean(otherAsk && !ownAsk);
    const id = view.scene.unavailableRequests
      ? "notice"
      : other
        ? "other"
        : "you";
    const group = ownerGroups.get(id);
    if (group) group.push(thing);
    else ownerGroups.set(id, [thing]);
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
  const titles = {
    notice: view.scene.unavailableRequests
      ? t("web.goalOutlines.now.unavailableRequests", {
          state: view.scene.unavailableRequests.state,
        })
      : "",
    other: t("web.goalOutlines.now.waitingOnOther"),
    you: outlineWords.waitingOnYou(t),
  };
  const groups: { id: string; title: string; rows: ReactNode }[] = [
    ...ownerGroups,
  ].map(([id, rows]) => ({
    id,
    title: titles[id],
    rows: rows.map(row),
  }));
  if (answered.length)
    groups.push({
      id: "answered",
      title: t("web.goalOutlines.request.answered"),
      rows: answered.map(row),
    });
  if (working.length)
    groups.push({
      id: "working",
      title: view.scene.unavailableRequests
        ? t("web.goalOutlines.now.lastWork")
        : t("web.goalOutlines.now.underWay"),
      rows: working.map(row),
    });
  if (bare) {
    return (
      <div className={local.bareGroups}>
        {groups.map(({ id, title, rows }) => (
          <div key={id} className={local.bareGroup}>
            {title && <h3 className={local.bareGroupTitle}>{title}</h3>}
            {rows}
          </div>
        ))}
        {view.standing && (
          <p>{chapter.spend ?? t("web.goalOutlines.history.spendMissing")}</p>
        )}
        <div className={local.bareActions}>
          {things.length > max && (
            <Button
              variant="ghost"
              size={view.phone ? "touch" : "page-action"}
              onClick={() => {
                open({ kind: "work" });
              }}
            >
              {t("web.goalOutlines.chapter.more", {
                count: things.length - max,
              })}
            </Button>
          )}
          <Button
            variant="ghost"
            size={view.phone ? "touch" : "page-action"}
            onClick={() => {
              open({ kind: "chapter", id: chapter.id });
            }}
          >
            {t("web.goalOutlines.live.allRecords")}
          </Button>
        </div>
      </div>
    );
  }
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
      {view.standing && (
        <p>{chapter.spend ?? t("web.goalOutlines.history.spendMissing")}</p>
      )}
    </NowChapterCard>
  );
}

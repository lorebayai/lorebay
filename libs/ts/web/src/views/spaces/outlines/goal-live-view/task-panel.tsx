"use client";

import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { followRouteLink } from "../../../../shell/route-navigation";
import { openThing } from "./chapter-panel";
import {
  siblings,
  type Scene,
  type TaskDestination,
  type Thing,
} from "./records";
import css from "./panel-content.module.css";
import type { PanelSelection, LiveView } from "./view-model";

export function openTaskDestination(
  destination: TaskDestination,
  view: LiveView,
  open: PanelSelection,
) {
  if (destination.kind === "record") openThing(view, destination.thing, open);
  else open({ kind: "step", id: destination.id });
}

export function taskNeighbors(scene: Scene, thing: Thing) {
  const tasks = siblings(scene, thing);
  const index = tasks.findIndex(({ id }) => id === thing.id);
  return {
    previous: index > 0 ? tasks[index - 1] : undefined,
    next: index >= 0 ? tasks[index + 1] : undefined,
  };
}

export function moveToTaskDestination(
  task: TaskDestination,
  view: LiveView,
  open: PanelSelection,
) {
  if (task.kind === "record") open({ kind: "task", id: task.id });
  else openTaskDestination(task, view, open);
}

export function TaskLinks({
  thing,
  view,
  open,
}: {
  thing: Thing;
  view: LiveView;
  open: PanelSelection;
}) {
  const t = useTranslations();
  const { previous, next } = taskNeighbors(view.scene, thing);
  const move = (task: TaskDestination) => {
    moveToTaskDestination(task, view, open);
  };
  return (
    <>
      <Button
        size="page-action"
        render={thing.href ? <a href={thing.href} /> : undefined}
        data-testid="goal-record-open-task"
        disabled={!thing.href}
        onClick={(event) => {
          if (thing.href) followRouteLink(event, thing.href, view.navigate);
        }}
        trailingIcon={ChevronRight}
      >
        {t("web.goalOutlines.menu.openTask")}
      </Button>
      <div className={css.taskPager} data-phone={view.phone || undefined}>
        <Button
          variant={view.phone ? "secondary" : "ghost"}
          size="page-action"
          aria-label={t("web.goalOutlines.menu.previousTask")}
          leadingIcon={ChevronLeft}
          disabled={!previous}
          onClick={() => {
            if (previous) move(previous);
          }}
        >
          {view.phone
            ? outlineWords.previous(t)
            : t("web.goalOutlines.menu.previousTask")}
        </Button>
        <Button
          variant={view.phone ? "secondary" : "ghost"}
          size="page-action"
          aria-label={t("web.goalOutlines.menu.nextTask")}
          trailingIcon={ChevronRight}
          disabled={!next}
          onClick={() => {
            if (next) move(next);
          }}
        >
          {view.phone
            ? outlineWords.next(t)
            : t("web.goalOutlines.menu.nextTask")}
        </Button>
      </div>
    </>
  );
}

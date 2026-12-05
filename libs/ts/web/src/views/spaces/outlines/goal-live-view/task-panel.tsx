"use client";

import { Button } from "@lorebay/ui/button";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { followRouteLink } from "../../../../shell/route-navigation";
import { openThing } from "./chapter-panel";
import { siblings, type TaskDestination, type Thing } from "./records";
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

export function TaskLinks({
  thing,
  view,
  open,
}: {
  thing: Thing;
  view: LiveView;
  open: PanelSelection;
}) {
  const tasks = siblings(view.scene, thing);
  const index = tasks.findIndex(({ id }) => id === thing.id);
  const previous = index > 0 ? tasks[index - 1] : undefined;
  const next = index >= 0 ? tasks[index + 1] : undefined;
  const move = (task: TaskDestination) => {
    if (task.kind === "record") open({ kind: "task", id: task.id });
    else openTaskDestination(task, view, open);
  };
  return (
    <>
      <Button
        size="page-action"
        render={thing.href ? <a href={thing.href} /> : undefined}
        disabled={!thing.href}
        onClick={(event) => {
          if (thing.href) followRouteLink(event, thing.href, view.navigate);
        }}
        trailingIcon={ChevronRight}
      >
        Open task
      </Button>
      <div className={css.taskPager} data-phone={view.phone || undefined}>
        <Button
          variant={view.phone ? "secondary" : "ghost"}
          size="page-action"
          aria-label="Previous task"
          leadingIcon={ChevronLeft}
          disabled={!previous}
          onClick={() => {
            if (previous) move(previous);
          }}
        >
          {view.phone ? "Previous" : "Previous task"}
        </Button>
        <Button
          variant={view.phone ? "secondary" : "ghost"}
          size="page-action"
          aria-label="Next task"
          trailingIcon={ChevronRight}
          disabled={!next}
          onClick={() => {
            if (next) move(next);
          }}
        >
          {view.phone ? "Next" : "Next task"}
        </Button>
      </div>
    </>
  );
}

"use client";

import { useTranslations } from "#translator";
import { PhoneSheetAction } from "@lorebay/ui/phone-sheet";
import {
  ArrowUpRight,
  ChevronLeft,
  ChevronRight,
  CircleCheck,
  ExternalLink,
  FileText,
  ListChecks,
  MessageSquarePlus,
  StickyNote,
} from "lucide-react";
import { OutlineActionMenu } from "../outline-menu";
import { openThing } from "./chapter-panel";
import {
  checkOf,
  findThing,
  siblings,
  type Chapter,
  type Step,
  type Thing,
} from "./records";
import { openTaskDestination } from "./task-panel";
import type { LiveView, Open } from "./view-model";

function isTaskThing(thing: Thing) {
  return ["working", "waiting", "stopped"].includes(thing.kind);
}

type RelatedItem =
  | { id: string; title: string; kind: "thing"; thing: Thing }
  | { id: string; title: string; kind: "step" };

function relatedItems(
  view: LiveView,
  links?: readonly string[],
): RelatedItem[] {
  if (!links?.length) return [];
  const items: RelatedItem[] = [];
  for (const id of links) {
    const thing = findThing(view.scene, id);
    if (thing) {
      items.push({ id, title: thing.title, kind: "thing", thing });
      continue;
    }
    const step = view.scene.steps.find((item) => item.id === id);
    if (step) items.push({ id, title: step.title, kind: "step" });
  }
  return items;
}

export function GoalChapterMenu({
  chapter,
  view,
  open,
}: {
  chapter: Chapter;
  view: LiveView;
  open: (target: Open) => void;
}) {
  const t = useTranslations();
  const at = view.scene.chapters.findIndex(({ id }) => id === chapter.id);
  const before = at > 0 ? view.scene.chapters[at - 1] : undefined;
  const after = at >= 0 ? view.scene.chapters[at + 1] : undefined;
  const hasTasks =
    chapter.tasksDone > 0 ||
    (chapter.tasksOpen ?? 0) > 0 ||
    (chapter.tasksFailed ?? 0) > 0 ||
    chapter.things.some(isTaskThing);
  return (
    <OutlineActionMenu
      label={t("web.outlines.menu.actionsFor", { title: chapter.name })}
      title={chapter.name}
      context={chapter.dates}
    >
      <PhoneSheetAction
        icon={FileText}
        onClick={() => {
          open({ kind: "chapter", id: chapter.id });
        }}
      >
        {t("web.outlines.menu.openChapter")}
      </PhoneSheetAction>
      {view.scene.plan && (
        <PhoneSheetAction
          icon={ListChecks}
          onClick={() => {
            open({ kind: "plan" });
          }}
        >
          {t("web.outlines.menu.openPlan")}
        </PhoneSheetAction>
      )}
      {before && (
        <PhoneSheetAction
          icon={ChevronLeft}
          onClick={() => {
            open({ kind: "chapter", id: before.id });
          }}
        >
          {t("web.outlines.menu.previousChapter")}
        </PhoneSheetAction>
      )}
      {after && (
        <PhoneSheetAction
          icon={ChevronRight}
          onClick={() => {
            open({ kind: "chapter", id: after.id });
          }}
        >
          {t("web.outlines.menu.nextChapter")}
        </PhoneSheetAction>
      )}
      {chapter.notes > 0 && (
        <PhoneSheetAction
          icon={StickyNote}
          onClick={() => {
            open({ kind: "notes", id: chapter.id });
          }}
        >
          {t("web.outlines.menu.notes", { count: chapter.notes })}
        </PhoneSheetAction>
      )}
      {hasTasks && view.tasksHref && (
        <PhoneSheetAction
          icon={ExternalLink}
          onClick={() => {
            if (view.tasksHref) view.navigate(view.tasksHref);
          }}
        >
          {t("web.outlines.menu.openTasks")}
        </PhoneSheetAction>
      )}
    </OutlineActionMenu>
  );
}

export function GoalThingMenu({
  thing,
  view,
  open,
  onSuggest,
}: {
  thing: Thing;
  view: LiveView;
  open: (target: Open) => void;
  onSuggest?: (target: Open, id: string) => void;
}) {
  const t = useTranslations();
  const isTask = isTaskThing(thing);
  const ask = view.askFor(thing.id);
  const other = view.scene.otherAsks?.find(
    (item) => item.id === thing.requestId || item.about.includes(thing.id),
  );
  const request = ask ?? other;
  const tasks = isTask ? siblings(view.scene, thing) : [];
  const index = tasks.findIndex(({ id }) => id === thing.id);
  const previous = index > 0 ? tasks[index - 1] : undefined;
  const next = index >= 0 ? tasks[index + 1] : undefined;
  const check = checkOf(view.scene, thing.check);
  const related = relatedItems(view, thing.links);
  return (
    <OutlineActionMenu
      label={t("web.outlines.menu.actionsFor", { title: thing.title })}
      title={thing.title}
      context={[thing.who, thing.date].filter(Boolean).join(" · ") || undefined}
    >
      {request && (
        <PhoneSheetAction
          icon={ArrowUpRight}
          onClick={() => {
            open({ kind: "request", id: request.id });
          }}
        >
          {ask?.act ?? t("web.outlines.menu.openRequest")}
        </PhoneSheetAction>
      )}
      <PhoneSheetAction
        icon={FileText}
        onClick={() => {
          openThing(view, thing, open);
        }}
      >
        {t("web.outlines.menu.openDetails")}
      </PhoneSheetAction>
      {isTask && thing.href && (
        <PhoneSheetAction
          icon={ExternalLink}
          onClick={() => {
            if (thing.href) view.navigate(thing.href);
          }}
        >
          {t("web.outlines.menu.openTask")}
        </PhoneSheetAction>
      )}
      {isTask && previous && (
        <PhoneSheetAction
          icon={ChevronLeft}
          onClick={() => {
            if (previous.kind === "record") {
              open({ kind: "task", id: previous.id });
            } else {
              openTaskDestination(previous, view, open);
            }
          }}
        >
          {t("web.outlines.menu.previousTask")}
        </PhoneSheetAction>
      )}
      {isTask && next && (
        <PhoneSheetAction
          icon={ChevronRight}
          onClick={() => {
            if (next.kind === "record") {
              open({ kind: "task", id: next.id });
            } else {
              openTaskDestination(next, view, open);
            }
          }}
        >
          {t("web.outlines.menu.nextTask")}
        </PhoneSheetAction>
      )}
      {isTask && view.canSuggest && (
        <PhoneSheetAction
          icon={MessageSquarePlus}
          onClick={() => {
            const target: Open = { kind: "task", id: thing.id };
            if (onSuggest) onSuggest(target, thing.id);
            else open(target);
          }}
        >
          {t("web.outlines.menu.suggestTo", { agent: view.scene.agent })}
        </PhoneSheetAction>
      )}
      {check && (
        <PhoneSheetAction
          icon={CircleCheck}
          onClick={() => {
            open({ kind: "check", id: check.id });
          }}
        >
          {t("web.outlines.menu.openCheck")}
        </PhoneSheetAction>
      )}
      {related.map((item) => (
        <PhoneSheetAction
          key={item.id}
          icon={ArrowUpRight}
          onClick={() => {
            if (item.kind === "thing") openThing(view, item.thing, open);
            else open({ kind: "step", id: item.id });
          }}
        >
          {t("web.outlines.menu.openNamed", { title: item.title })}
        </PhoneSheetAction>
      ))}
    </OutlineActionMenu>
  );
}

export function GoalStepMenu({
  step,
  view,
  open,
  onSuggest,
}: {
  step: Step;
  view: LiveView;
  open: (target: Open) => void;
  onSuggest?: (target: Open, id: string) => void;
}) {
  const t = useTranslations();
  const verified = view.scene.checks.find(({ key }) => key === step.verifies);
  const check = verified ?? checkOf(view.scene, step.check);
  const related = relatedItems(view, step.links);
  return (
    <OutlineActionMenu
      label={t("web.outlines.menu.actionsFor", { title: step.title })}
      title={step.title}
      context={step.line || undefined}
    >
      <PhoneSheetAction
        icon={FileText}
        onClick={() => {
          open({ kind: "step", id: step.id });
        }}
      >
        {t("web.outlines.menu.openStep")}
      </PhoneSheetAction>
      {view.canSuggest && (
        <PhoneSheetAction
          icon={MessageSquarePlus}
          onClick={() => {
            const target: Open = { kind: "step", id: step.id };
            if (onSuggest) onSuggest(target, step.id);
            else open(target);
          }}
        >
          {t("web.outlines.menu.suggestTo", { agent: view.scene.agent })}
        </PhoneSheetAction>
      )}
      {check && (
        <PhoneSheetAction
          icon={CircleCheck}
          onClick={() => {
            open({ kind: "check", id: check.id });
          }}
        >
          {t("web.outlines.menu.openCheck")}
        </PhoneSheetAction>
      )}
      {view.scene.plan && (
        <PhoneSheetAction
          icon={ListChecks}
          onClick={() => {
            open({ kind: "plan" });
          }}
        >
          {t("web.outlines.menu.openPlan")}
        </PhoneSheetAction>
      )}
      {related.map((item) => (
        <PhoneSheetAction
          key={item.id}
          icon={ArrowUpRight}
          onClick={() => {
            if (item.kind === "thing") openThing(view, item.thing, open);
            else open({ kind: "step", id: item.id });
          }}
        >
          {t("web.outlines.menu.openNamed", { title: item.title })}
        </PhoneSheetAction>
      ))}
    </OutlineActionMenu>
  );
}

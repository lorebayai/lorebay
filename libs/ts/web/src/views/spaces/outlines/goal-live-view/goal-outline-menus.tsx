"use client";

import { outlineWords } from "../outline-words";
import { isolateText } from "../task-live-view/model";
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
import { requestAction } from "./request-bar";
import { openThing } from "./chapter-panel";
import { relatedWork } from "./record-panel";
import { checkOf, type Chapter, type Step, type Thing } from "./records";
import { moveToTaskDestination, taskNeighbors } from "./task-panel";
import type { LiveView, Open } from "./view-model";

export type OpenGoalPanel = (target: Open, origin?: HTMLElement) => void;
export type OpenGoalSuggest = (
  target: Open,
  id: string,
  origin?: HTMLElement,
) => void;

function isTaskThing(thing: Thing) {
  return ["working", "waiting", "stopped"].includes(thing.kind);
}

export function GoalChapterMenu({
  chapter,
  view,
  open,
}: {
  chapter: Chapter;
  view: LiveView;
  open: OpenGoalPanel;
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
      recordId={chapter.id}
      label={outlineWords.actionsFor(t, { title: isolateText(chapter.name) })}
      title={chapter.name}
      context={chapter.dates}
    >
      {(getOrigin) => (
        <>
          <PhoneSheetAction
            icon={FileText}
            data-testid="outline-all-records"
            onClick={() => {
              open({ kind: "chapter", id: chapter.id }, getOrigin());
            }}
          >
            {outlineWords.openChapter(t)}
          </PhoneSheetAction>
          {view.scene.plan && (
            <PhoneSheetAction
              icon={ListChecks}
              data-testid="outline-open-plan"
              onClick={() => {
                open({ kind: "plan" }, getOrigin());
              }}
            >
              {t("web.goalOutlines.menu.openPlan")}
            </PhoneSheetAction>
          )}
          {before && (
            <PhoneSheetAction
              icon={ChevronLeft}
              data-testid="outline-previous-chapter"
              onClick={() => {
                open({ kind: "chapter", id: before.id }, getOrigin());
              }}
            >
              {outlineWords.previousChapter(t)}
            </PhoneSheetAction>
          )}
          {after && (
            <PhoneSheetAction
              icon={ChevronRight}
              onClick={() => {
                open({ kind: "chapter", id: after.id }, getOrigin());
              }}
            >
              {outlineWords.nextChapter(t)}
            </PhoneSheetAction>
          )}
          {chapter.notes > 0 && (
            <PhoneSheetAction
              icon={StickyNote}
              data-testid="outline-chapter-notes"
              onClick={() => {
                open({ kind: "notes", id: chapter.id }, getOrigin());
              }}
            >
              {outlineWords.notes(t, { count: chapter.notes })}
            </PhoneSheetAction>
          )}
          {hasTasks && view.tasksHref && (
            <PhoneSheetAction
              icon={ExternalLink}
              onClick={() => {
                if (view.tasksHref) view.navigate(view.tasksHref);
              }}
            >
              {t("web.goalOutlines.menu.openTasks")}
            </PhoneSheetAction>
          )}
        </>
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
  open: OpenGoalPanel;
  onSuggest: OpenGoalSuggest;
}) {
  const t = useTranslations();
  const isTask = isTaskThing(thing);
  const ask = view.askFor(thing.id);
  const other = view.scene.otherAsks?.find(
    (item) => item.id === thing.requestId || item.about.includes(thing.id),
  );
  const request = ask ?? other;
  const { previous, next } = isTask
    ? taskNeighbors(view.scene, thing)
    : { previous: undefined, next: undefined };
  const check = checkOf(view.scene, thing.check);
  const related = relatedWork(view, thing.links);
  return (
    <OutlineActionMenu
      recordId={thing.id}
      label={outlineWords.actionsFor(t, { title: isolateText(thing.title) })}
      title={thing.title}
      context={
        thing.who && thing.date
          ? t.rich("web.goalOutlines.menu.context", {
              person: () => <bdi>{thing.who}</bdi>,
              date: () => <bdi>{thing.date}</bdi>,
            })
          : (thing.who ?? thing.date)
      }
    >
      {(getOrigin) => {
        const openFromMenu = (target: Open) => {
          open(target, getOrigin());
        };
        return (
          <>
            {request && (
              <PhoneSheetAction
                icon={ArrowUpRight}
                onClick={() => {
                  openFromMenu({ kind: "request", id: request.id });
                }}
              >
                {ask ? requestAction(t, ask.act) : outlineWords.openRequest(t)}
              </PhoneSheetAction>
            )}
            <PhoneSheetAction
              icon={FileText}
              data-testid="outline-open-details"
              onClick={() => {
                openFromMenu({
                  kind: isTask ? "task" : "record",
                  id: thing.id,
                });
              }}
            >
              {outlineWords.openDetails(t)}
            </PhoneSheetAction>
            {isTask && thing.href && (
              <PhoneSheetAction
                icon={ExternalLink}
                data-testid="outline-open-task"
                onClick={() => {
                  if (thing.href) view.navigate(thing.href);
                }}
              >
                {t("web.goalOutlines.menu.openTask")}
              </PhoneSheetAction>
            )}
            {isTask && previous && (
              <PhoneSheetAction
                icon={ChevronLeft}
                onClick={() => {
                  moveToTaskDestination(previous, view, openFromMenu);
                }}
              >
                {t("web.goalOutlines.menu.previousTask")}
              </PhoneSheetAction>
            )}
            {isTask && next && (
              <PhoneSheetAction
                icon={ChevronRight}
                onClick={() => {
                  moveToTaskDestination(next, view, openFromMenu);
                }}
              >
                {t("web.goalOutlines.menu.nextTask")}
              </PhoneSheetAction>
            )}
            {isTask && view.canSuggest && (
              <PhoneSheetAction
                icon={MessageSquarePlus}
                data-testid="outline-suggest-task"
                onClick={() => {
                  onSuggest(
                    { kind: "task", id: thing.id },
                    thing.id,
                    getOrigin(),
                  );
                }}
              >
                {outlineWords.suggestTo(t, {
                  agent: isolateText(thing.who ?? view.scene.agent),
                })}
              </PhoneSheetAction>
            )}
            {check && (
              <PhoneSheetAction
                icon={CircleCheck}
                onClick={() => {
                  openFromMenu({ kind: "check", id: check.id });
                }}
              >
                {t("web.goalOutlines.menu.openCheck")}
              </PhoneSheetAction>
            )}
            {related.map((item) => (
              <PhoneSheetAction
                key={item.id}
                icon={ArrowUpRight}
                onClick={() => {
                  if (item.kind === "thing")
                    openThing(view, item.thing, openFromMenu);
                  else openFromMenu({ kind: "step", id: item.id });
                }}
              >
                {outlineWords.openNamed(t, { title: isolateText(item.title) })}
              </PhoneSheetAction>
            ))}
          </>
        );
      }}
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
  open: OpenGoalPanel;
  onSuggest: OpenGoalSuggest;
}) {
  const t = useTranslations();
  const verified = view.scene.checks.find(({ key }) => key === step.verifies);
  const check = verified ?? checkOf(view.scene, step.check);
  const related = relatedWork(view, step.links);
  return (
    <OutlineActionMenu
      recordId={step.id}
      label={outlineWords.actionsFor(t, { title: isolateText(step.title) })}
      title={step.title}
      context={step.line || undefined}
    >
      {(getOrigin) => {
        const openFromMenu = (target: Open) => {
          open(target, getOrigin());
        };
        return (
          <>
            <PhoneSheetAction
              icon={FileText}
              onClick={() => {
                openFromMenu({ kind: "step", id: step.id });
              }}
            >
              {t("web.goalOutlines.menu.openStep")}
            </PhoneSheetAction>
            {view.canSuggest && (
              <PhoneSheetAction
                icon={MessageSquarePlus}
                onClick={() => {
                  onSuggest(
                    { kind: "step", id: step.id },
                    step.id,
                    getOrigin(),
                  );
                }}
              >
                {outlineWords.suggestTo(t, {
                  agent: isolateText(view.scene.agent),
                })}
              </PhoneSheetAction>
            )}
            {check && (
              <PhoneSheetAction
                icon={CircleCheck}
                onClick={() => {
                  openFromMenu({ kind: "check", id: check.id });
                }}
              >
                {t("web.goalOutlines.menu.openCheck")}
              </PhoneSheetAction>
            )}
            {view.scene.plan && (
              <PhoneSheetAction
                icon={ListChecks}
                onClick={() => {
                  openFromMenu({ kind: "plan" });
                }}
              >
                {t("web.goalOutlines.menu.openPlan")}
              </PhoneSheetAction>
            )}
            {related.map((item) => (
              <PhoneSheetAction
                key={item.id}
                icon={ArrowUpRight}
                onClick={() => {
                  if (item.kind === "thing")
                    openThing(view, item.thing, openFromMenu);
                  else openFromMenu({ kind: "step", id: item.id });
                }}
              >
                {outlineWords.openNamed(t, { title: isolateText(item.title) })}
              </PhoneSheetAction>
            ))}
          </>
        );
      }}
    </OutlineActionMenu>
  );
}

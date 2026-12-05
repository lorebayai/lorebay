"use client";

import { RecordList } from "@lorebay/ui/goal-live-road";
import { Link } from "@lorebay/ui/link";
import { Pip, Share, StationGlyph } from "@lorebay/ui/goal-live-road";
import { followRouteLink } from "../../../../shell/route-navigation";
import { Mark } from "./actors";
import { RecordRow as Row } from "@lorebay/ui/goal-live-road";
import { openThing } from "./chapter-panel";
import {
  checkOf,
  planTaskDestination,
  type PlanTask,
  type Step,
} from "./records";
import { openTaskDestination } from "./task-panel";
import css from "./panel-content.module.css";
import type { PanelSelection, LiveView } from "./view-model";

function StepRow({ step, open }: { step: Step; open: PanelSelection }) {
  return (
    <Row
      title={step.title}
      line={step.line}
      mark={
        step.needs ? <Mark name={step.needs} /> : <StationGlyph kind="plan" />
      }
      onClick={() => {
        open({ kind: "step", id: step.id });
      }}
    />
  );
}

const taskStates = {
  done: "Done",
  live: "Under way",
  planned: "Planned",
  failed: "Failed",
  canceled: "Canceled",
};

function PlanTaskRow({
  task,
  view,
  open,
}: {
  task: PlanTask;
  view: LiveView;
  open: PanelSelection;
}) {
  const destination = planTaskDestination(view.scene, task);
  return (
    <Row
      title={task.title}
      line={task.line ?? taskStates[task.state]}
      onClick={
        destination
          ? () => {
              openTaskDestination(destination, view, open);
            }
          : undefined
      }
    />
  );
}

export function PlanRecords({
  view,
  open,
  brief,
}: {
  view: LiveView;
  open: PanelSelection;
  brief?: boolean;
}) {
  const { scene } = view;
  const outside = view.live?.things.filter((thing) => thing.outside) ?? [];
  const tracks = [
    ...new Set(
      scene.steps.filter((item) => !item.proposed).map((step) => step.check),
    ),
  ];
  const proposals = scene.steps.filter((step) => step.proposed);
  const folded = scene.tasks >= 50;

  if (!scene.plan && !scene.steps.length)
    return (
      <p className={css.paragraph}>
        {scene.ended
          ? "No work left in the plan."
          : "The first plan isn’t in yet."}
      </p>
    );

  return (
    <div className={css.records}>
      {scene.plan && (
        <section className={css.group}>
          <h3>
            Plan revision{" "}
            {scene.plan.number}
          </h3>
          <p className={css.paragraph}>
            {scene.plan.done} of {scene.plan.total} items done ·{" "}
            {scene.plan.discovered} discovered
            {scene.plan.discoveredSince &&
              ` since revision ${String(scene.plan.discoveredSince)}`}
          </p>
          {!brief && (
            <>
              <p className={css.paragraph}>{scene.plan.reason}</p>
              <p className={css.paragraph}>{scene.plan.difference}</p>
              {Boolean(scene.plan.canceled?.length) && (
                <p className={css.paragraph}>
                  Canceled · {scene.plan.canceled?.join(", ")}
                </p>
              )}
              {Boolean(scene.plan.leftOut?.length) && (
                <p className={css.paragraph}>
                  Left out · {scene.plan.leftOut?.join(", ")}
                </p>
              )}
            </>
          )}
        </section>
      )}
      {!brief && scene.milestones.length > 0 && (
        <section className={css.group}>
          <h3>Milestones</h3>
          <RecordList>
            {scene.milestones.map((milestone) => {
              const words = `${String(milestone.done)} done · ${String(milestone.live)} under way · ${String(milestone.planned)} planned${milestone.failed ? ` · ${String(milestone.failed)} failed` : ""}`;
              const tasks = scene.planTasks?.filter(
                (task) =>
                  task.milestone === milestone.id &&
                  !task.outside &&
                  (!folded || task.state === "live" || task.state === "failed"),
              );
              const served = checkOf(scene, milestone.check);
              const filters = [
                ["done", milestone.done, "settled"],
                ["planned", milestone.planned, "planned"],
              ] as const;
              return (
                <li key={milestone.id} className={css.milestone}>
                  <details>
                    <summary>
                      <strong>{milestone.name}</strong>
                      {served && (
                        <span className={css.person}>
                          <Pip state={served.state} size={20} /> {served.name}
                        </span>
                      )}
                      <span>{words}</span>
                      <Share {...milestone} label={words} />
                    </summary>
                    {Boolean(tasks?.length) && (
                      <RecordList className={css.indentedList}>
                        {tasks?.map((task) => (
                          <PlanTaskRow
                            key={task.id}
                            task={task}
                            view={view}
                            open={open}
                          />
                        ))}
                      </RecordList>
                    )}
                    {folded && (
                      <div className={css.milestoneLinks}>
                        {filters
                          .filter(([, total]) => total > 0)
                          .map(([filter, total, label]) => (
                            <Link
                              key={filter}
                              href={view.tasksHref}
                              render={view.tasksHref ? undefined : <span />}
                              onClick={(event) => {
                                if (view.tasksHref)
                                  followRouteLink(
                                    event,
                                    view.tasksHref,
                                    view.navigate,
                                  );
                              }}
                            >
                              {total} {label} tasks
                            </Link>
                          ))}
                      </div>
                    )}
                  </details>
                </li>
              );
            })}
          </RecordList>
        </section>
      )}
      {(brief || !scene.planTasks?.length ? tracks : []).map((id) => {
        const check = checkOf(scene, id);
        return (
          <section className={css.group} key={id ?? "other"}>
            <h3>{check?.name ?? "Other work"}</h3>
            <RecordList>
              {scene.steps
                .filter((item) => !item.proposed && item.check === id)
                .map((step) => (
                  <StepRow key={step.id} step={step} open={open} />
                ))}
            </RecordList>
          </section>
        );
      })}
      {!brief &&
        Boolean(
          scene.planTasks?.some((task) => !task.milestone && !task.outside),
        ) && (
          <section className={css.group}>
            <h3>Tasks in the plan</h3>
            <RecordList>
              {scene.planTasks
                ?.filter((task) => !task.milestone && !task.outside)
                .map((task) => (
                  <PlanTaskRow
                    key={task.id}
                    task={task}
                    view={view}
                    open={open}
                  />
                ))}
            </RecordList>
          </section>
        )}
      {outside.length > 0 && (
        <section className={css.group}>
          <h3>Not in the plan</h3>
          <RecordList>
            {outside.map((thing) => (
              <Row
                key={thing.id}
                title={thing.title}
                line={thing.line}
                onClick={() => {
                  openThing(view, thing, open);
                }}
              />
            ))}
          </RecordList>
        </section>
      )}
      {proposals.length > 0 && (
        <section className={css.group}>
          <h3>Proposed</h3>
          <RecordList>
            {proposals.map((step) => (
              <StepRow key={step.id} step={step} open={open} />
            ))}
          </RecordList>
        </section>
      )}
    </div>
  );
}

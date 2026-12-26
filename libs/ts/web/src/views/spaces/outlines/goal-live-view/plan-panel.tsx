"use client";

import type { Translate } from "@lorebay/ui/messages";
import { useFormats } from "@lorebay/ui/format";
import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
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
      recordId={step.id}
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
  done: (t: Translate) => outlineWords.statusDone(t),
  live: (t: Translate) => t("web.goalOutlines.now.underWay"),
  planned: (t: Translate) => outlineWords.statusPlanned(t),
  failed: (t: Translate) => outlineWords.statusFailed(t),
  canceled: (t: Translate) => outlineWords.statusCanceled(t),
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
  const t = useTranslations();
  const destination = planTaskDestination(view.scene, task);
  return (
    <Row
      title={task.title}
      recordId={task.id}
      line={task.line ?? taskStates[task.state](t)}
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
  const formats = useFormats();
  const t = useTranslations();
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
          ? t("web.goalOutlines.plan.noneLeft")
          : t("web.goalOutlines.plan.firstMissing")}
      </p>
    );

  return (
    <div className={css.records} data-testid="goal-plan-records">
      {scene.plan && (
        <section className={css.group}>
          <h3>
            {t("web.goalOutlines.plan.revision", {
              revision: scene.plan.number,
            })}
          </h3>
          <p className={css.paragraph}>
            {t("web.goalOutlines.plan.progress", {
              done: scene.plan.done,
              total: scene.plan.total,
              discovered: scene.plan.discovered,
              since: scene.plan.discoveredSince ?? 0,
            })}
          </p>
          {!brief && (
            <>
              <p className={css.paragraph}>{scene.plan.reason}</p>
              <p className={css.paragraph}>{scene.plan.difference}</p>
              {Boolean(scene.plan.canceled?.length) && (
                <p className={css.paragraph}>
                  {t("web.goalOutlines.plan.canceled", {
                    items: formats.list(scene.plan.canceled ?? [], "comma"),
                  })}
                </p>
              )}
              {Boolean(scene.plan.leftOut?.length) && (
                <p className={css.paragraph}>
                  {t("web.goalOutlines.plan.leftOut", {
                    items: formats.list(scene.plan.leftOut ?? [], "comma"),
                  })}
                </p>
              )}
            </>
          )}
        </section>
      )}
      {!brief && scene.milestones.length > 0 && (
        <section className={css.group}>
          <h3>{t("web.goalOutlines.plan.milestones")}</h3>
          <RecordList>
            {scene.milestones.map((milestone) => {
              const words = t("web.goalOutlines.plan.milestoneProgress", {
                done: milestone.done,
                live: milestone.live,
                planned: milestone.planned,
                failed: milestone.failed ?? 0,
              });
              const tasks = scene.planTasks?.filter(
                (task) =>
                  task.milestone === milestone.id &&
                  !task.outside &&
                  (!folded || task.state === "live" || task.state === "failed"),
              );
              const served = checkOf(scene, milestone.check);
              const filters = [
                ["done", milestone.done, "web.goalOutlines.plan.settledTasks"],
                [
                  "planned",
                  milestone.planned,
                  "web.goalOutlines.plan.plannedTasks",
                ],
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
                              {t(label, { count: total })}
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
            <h3>{check?.name ?? t("web.goalOutlines.plan.otherWork")}</h3>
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
            <h3>{t("web.goalOutlines.plan.tasksInPlan")}</h3>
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
          <h3>{t("web.goalOutlines.plan.outside")}</h3>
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
          <h3>{t("web.goalOutlines.plan.proposed")}</h3>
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

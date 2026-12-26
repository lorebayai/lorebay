import { useTranslations } from "#translator";
import { Icon } from "../../../icon";
import { Check, X } from "lucide-react";
import { RecordMark, type RoadActor } from "./record-mark";
import type { Thing } from "./records";
import css from "./task-outline.module.css";

export function TaskBody({ thing, actor }: { thing: Thing; actor: RoadActor }) {
  const t = useTranslations();
  const steps = thing.steps;
  const run = thing.run ?? [
    { title: thing.line, when: thing.date ?? "", state: "live" as const },
  ];
  return (
    <div className={css.panelBody} data-bare>
      {steps && (
        <div className={css.panelFigure}>
          {t.rich("ui.goalLive.taskBody.steps", {
            done: steps[0],
            total: steps[1],
            figure: (chunks) => <strong>{chunks}</strong>,
            unit: (chunks) => <span>{chunks}</span>,
          })}
          <span className={css.bars} aria-hidden="true">
            {Array.from({ length: steps[1] }, (_, i) => (
              <i
                key={i}
                data-done={i < steps[0] || undefined}
                data-now={i === steps[0] || undefined}
              />
            ))}
          </span>
        </div>
      )}
      <ol className={css.run}>
        {run.map(({ title, when, state }, index) => (
          <li key={index} data-state={state}>
            <span className={css.runMark}>
              {state === "done" ? (
                <Icon icon={Check} />
              ) : state === "stopped" ? (
                <Icon icon={X} />
              ) : (
                <RecordMark actor={actor} size="sm" />
              )}
            </span>
            <span>
              <strong>{title}</strong>
              <small>{when}</small>
            </span>
          </li>
        ))}
      </ol>
      {thing.outside && (
        <p className={css.outside}>{t("ui.goalLive.taskBody.notInPlan")}</p>
      )}
      {thing.repair && <p className={css.outside}>{thing.repair}</p>}
    </div>
  );
}

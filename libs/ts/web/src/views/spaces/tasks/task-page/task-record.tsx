import { useTranslations } from "#translator";
import { forWhom, Name, TaskLink as Link, Who } from "./frame";
import type { ReactNode } from "react";
import { isReleased } from "../../../../capabilities";
import type { TaskView } from "./use-task";
import css from "./task-record.module.css";

export interface TaskRecord {
  created?: string;
  started?: string;
  ended?: string;
  attempt?: number;
  peopleSteppedIn?: readonly { who: string; words: string }[];
  related?: readonly { title: string; href: string; state: string }[];
}

function RecordRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd>{value}</dd>
    </div>
  );
}

export function TaskRecordFacts({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, taskRecord } = view;
  const goal = scene.facts.find((fact) => fact.id === "goal");
  const goalValue = goal?.href ? (
    <Link href={goal.href}>{goal.value}</Link>
  ) : (
    (goal?.value ?? t("web.tasks.taskPage.unfiled"))
  );
  const showGoal = goal || isReleased("goal_page", view.navigation.released);

  return (
    <>
      <RecordRow
        label={t("web.tasks.taskPage.taskKeyLabel")}
        value={scene.key}
      />
      {showGoal && (
        <RecordRow
          label={t("web.tasks.taskPage.goalLabel")}
          value={goalValue}
        />
      )}
      {taskRecord?.attempt !== undefined && taskRecord.attempt > 1 && (
        <RecordRow
          label={t("web.tasks.taskPage.attemptLabel")}
          value={taskRecord.attempt}
        />
      )}
      {taskRecord?.created && (
        <RecordRow
          label={t("web.tasks.taskPage.createdLabel")}
          value={taskRecord.created}
        />
      )}
      {taskRecord?.started && (
        <RecordRow
          label={t("web.tasks.taskPage.startedLabel")}
          value={taskRecord.started}
        />
      )}
      {taskRecord?.ended && (
        <RecordRow
          label={t("web.tasks.taskPage.endedLabel")}
          value={taskRecord.ended}
        />
      )}
      <RecordRow
        label={t("web.tasks.taskPage.worksForLabel")}
        value={<Who name={scene.sponsor} words={forWhom(t, scene)} size="xs" />}
      />
    </>
  );
}

export function ResultRecord({ view }: { view: TaskView }) {
  const t = useTranslations();
  const { scene, taskRecord } = view;
  const steps = taskRecord?.peopleSteppedIn;
  const { confidence } = view;
  const confidenceParts = [confidence?.level, confidence?.words]
    .map((part) => part?.trim())
    .filter(Boolean);
  const related = taskRecord?.related;
  return (
    <dl className={css.record}>
      <TaskRecordFacts view={view} />
      {scene.kind === "delivered" && scene.headline && (
        <div>
          <dt>{t("web.tasks.taskPage.headlineLabel")}</dt>
          <dd>
            {t.rich("web.tasks.taskPage.agentSaysQuote", {
              agent: () => <Name name={scene.agent} harness={scene.harness} />,
              q: () => <q>{scene.headline}</q>,
            })}
          </dd>
        </div>
      )}
      {confidenceParts.length > 0 && (
        <div>
          <dt>{t("web.tasks.taskPage.confidenceHeading")}</dt>
          <dd>
            {t.rich("web.tasks.taskPage.agentSaysQuote", {
              agent: () => <Name name={scene.agent} harness={scene.harness} />,
              q: () => <q>{confidenceParts.join(". ")}</q>,
            })}
          </dd>
        </div>
      )}
      {Boolean(steps?.length) && (
        <div>
          <dt>{t("web.tasks.taskPage.peopleSteppedIn")}</dt>
          <dd>
            <ul>
              {steps?.map(({ who, words }) => (
                <li key={words}>
                  <Who name={who} size="xs" /> <q>{words}</q>
                </li>
              ))}
            </ul>
          </dd>
        </div>
      )}
      {Boolean(related?.length) && (
        <div>
          <dt>{t("web.tasks.taskPage.relatedTasks")}</dt>
          <dd>
            <ul>
              {related?.map(({ title, href, state }) => (
                <li key={href}>
                  <Link
                    href={href}
                    onClick={(event) => {
                      if (
                        event.button !== 0 ||
                        event.ctrlKey ||
                        event.metaKey ||
                        event.shiftKey ||
                        event.altKey
                      )
                        return;
                      event.preventDefault();
                      view.navigate(href);
                    }}
                  >
                    {title}
                  </Link>{" "}
                  <span>· {state}</span>
                </li>
              ))}
            </ul>
          </dd>
        </div>
      )}
    </dl>
  );
}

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
  const { scene, taskRecord } = view;
  const goal = scene.facts.find((fact) => fact.id === "goal");
  const goalValue = goal?.href ? (
    <Link href={goal.href}>{goal.value}</Link>
  ) : (
    (goal?.value ?? "Unfiled")
  );
  const showGoal = goal || isReleased("goal_page", view.navigation.released);

  return (
    <>
      <RecordRow label="Task key" value={scene.key} />
      {showGoal && <RecordRow label="Goal" value={goalValue} />}
      {taskRecord?.attempt !== undefined && taskRecord.attempt > 1 && (
        <RecordRow label="Attempt" value={taskRecord.attempt} />
      )}
      {taskRecord?.created && (
        <RecordRow label="Created" value={taskRecord.created} />
      )}
      {taskRecord?.started && (
        <RecordRow label="Started" value={taskRecord.started} />
      )}
      {taskRecord?.ended && (
        <RecordRow label="Ended" value={taskRecord.ended} />
      )}
      <RecordRow
        label="Works for"
        value={<Who name={scene.sponsor} words={forWhom(scene)} size="xs" />}
      />
    </>
  );
}

export function ResultRecord({ view }: { view: TaskView }) {
  const { scene, taskRecord } = view;
  const steps = taskRecord?.peopleSteppedIn;
  const { confidence } = view;
  const related = taskRecord?.related;
  return (
    <dl className={css.record}>
      <TaskRecordFacts view={view} />
      {scene.kind === "delivered" && (
        <>
          {scene.headline && (
            <div>
              <dt>Headline</dt>
              <dd>
                <Name name={scene.agent} /> says <q>{scene.headline}</q>
              </dd>
            </div>
          )}
          {(confidence?.level || confidence?.words) && (
            <div>
              <dt>Confidence</dt>
              <dd>
                <Name name={scene.agent} /> says{" "}
                <q>
                  {[confidence.level, confidence.words]
                    .filter(Boolean)
                    .join(". ")}
                </q>
              </dd>
            </div>
          )}
        </>
      )}
      {steps && (
        <div>
          <dt>People stepped in</dt>
          <dd>
            {steps.length ? (
              <ul>
                {steps.map(({ who, words }) => (
                  <li key={words}>
                    <Who name={who} size="xs" /> <q>{words}</q>
                  </li>
                ))}
              </ul>
            ) : (
              "None stated"
            )}
          </dd>
        </div>
      )}
      {Boolean(related?.length) && (
        <div>
          <dt>Related tasks</dt>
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

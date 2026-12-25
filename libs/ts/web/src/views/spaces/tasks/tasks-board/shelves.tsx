"use client";

import { useLocale } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Card } from "@lorebay/ui/card";
import { CheckPip, type CheckPipState } from "@lorebay/ui/check-pips";
import { Meter, MeterIndicator, MeterTrack } from "@lorebay/ui/meter";
import { StatusLabel, type StatusState } from "@lorebay/ui/status-label";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useState } from "react";
import { money } from "../../goals/goal-page/goal-model";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Dot, Face } from "@lorebay/ui/space-list";
import { resultKind, type Task } from "../tasks-list/tasks-list-model";
import {
  oldestWait,
  isWaitingOnReader,
  statusWord,
  stylesFor,
  TaskMark,
} from "../tasks-list/task-appearance";
import css from "./shelf-layout.module.css";
import { TaskFold } from "../tasks-list/task-fold";
import { CardAgent, type GroupBy } from "./kanban-board";
import shelves from "./shelves.module.css";

function ShelfFold({
  initiallyOpen = false,
  reveal,
  ...props
}: Parameters<typeof TaskFold>[0] & {
  initiallyOpen?: boolean;
  reveal: boolean;
}) {
  const [open, setOpen] = useState<boolean>();
  return (
    <TaskFold
      {...props}
      open={reveal || (open ?? initiallyOpen)}
      onOpenChange={setOpen}
    />
  );
}

function ShelfQuestion({ words }: { words: string }) {
  const date =
    /(\b(?:Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec)\s+\d{1,2}\b[?!.,]?)/g;
  return words.split(date).map((part, index) =>
    index % 2 ? (
      <span key={index} className={shelves.date}>
        {part}
      </span>
    ) : (
      part
    ),
  );
}

function ShelfReviewCover({ task }: { task: Task }) {
  if (task.cover === null) return null;
  return (
    <FileThumbnail
      preview={
        task.cover ?? { kind: "cover", file: { kind: resultKind(task.result) } }
      }
    />
  );
}

function shelfRackStatus(tasks: Task[], reader: string, readerId?: string) {
  const waiting = tasks.filter((task) => task.group === "waiting");
  const ownRequest = waiting.find((task) =>
    isWaitingOnReader(task, reader, readerId),
  );
  if (ownRequest) return statusWord(ownRequest, reader, readerId);

  const latest = [...tasks]
    .filter((task) => task.minutes !== undefined)
    .sort((a, b) => (a.minutes ?? Infinity) - (b.minutes ?? Infinity))[0];
  if (latest?.status === "failed") return "Failed";

  const quiet = tasks.find((task) => task.status === "quiet");
  if (quiet) return quiet.reason;
  if (waiting[0]) return statusWord(waiting[0], reader, readerId);
  if (tasks.some((task) => task.status === "working")) return "Working";
  return latest?.age ? "Idle · " + latest.age : "Idle";
}

export type ShelfGoalRecord = {
  id: string;
  key: string;
  spaceId: string;
  name: string;
  href: string;
  state: StatusState<"goal">;
  checks: readonly { key: string; state: CheckPipState }[];
  passed: number;
  total: number;
  budget?: { used: number; cap: number };
  pace?: number;
  due?: string;
};

function ShelfGoal({
  goal,
  name,
  phone,
}: {
  goal?: ShelfGoalRecord;
  name: string;
  phone: boolean;
}) {
  const locale = useLocale();
  if (!goal) return <h3 className={shelves.goalName}>{name}</h3>;
  const failed = goal.checks.find((check) => check.state === "failed");
  const budget = !phone && "budget" in goal ? goal.budget : undefined;
  const today = goal.pace ?? 0;

  return (
    <header className={shelves.goalGlyph}>
      <h3 className={shelves.goalName}>
        <a href={goal.href}>{goal.name}</a>
      </h3>
      <div className={shelves.goalFacts}>
        <span className={shelves.goalHealth}>
          <StatusLabel object="goal" state={goal.state} />
          {failed && <span>{failed.key} failed</span>}
        </span>
        <span className={shelves.goalChecks}>
          {goal.checks.map((check) => (
            <CheckPip key={check.key} state={check.state} size="md" />
          ))}
          <span>
            <bdi>
              {goal.passed} of {goal.total}
            </bdi>{" "}
            checks
          </span>
        </span>
        {budget && (
          <div className={shelves.goalBudget}>
            <span>
              Spend{" "}
              <bdi>
                {money(locale, budget.used)} of {money(locale, budget.cap)}
              </bdi>
            </span>
            <div className={shelves.goalSpend}>
              <Meter
                className={shelves.spendMeter}
                aria-label="Budget spent"
                aria-valuetext={`${money(locale, budget.used)} of ${money(locale, budget.cap)}, ahead of today`}
                value={budget.used}
                max={budget.cap}
              >
                <MeterTrack>
                  <MeterIndicator />
                </MeterTrack>
              </Meter>
              <Tooltip>
                <TooltipTrigger
                  render={<span role="img" tabIndex={0} />}
                  className={shelves.goalToday}
                  style={{ insetInlineStart: `${String(today * 100)}%` }}
                  aria-label={`Today, ${String(Math.round(today * 100))}% of the time to ${goal.due ?? "the deadline"} is gone`}
                />
                <TooltipContent>
                  Today · {Math.round(today * 100)}% of the time to{" "}
                  {goal.due ?? "the deadline"}
                </TooltipContent>
              </Tooltip>
            </div>
          </div>
        )}
      </div>
    </header>
  );
}

export function Shelves({
  tasks,
  allTasks,
  agentNames,
  goalRecords,
  open,
  active,
  phone,
  groupBy,
  currentReader,
  currentReaderId,
  unseen,
  anchorTaskKey,
}: {
  tasks: Task[];
  allTasks: Task[];
  agentNames: readonly string[];
  goalRecords?: Readonly<Record<string, ShelfGoalRecord>>;
  open: (id: string, trigger: HTMLElement) => void;
  active?: string;
  phone: boolean;
  groupBy: GroupBy;
  currentReader: string;
  currentReaderId?: string;
  unseen?: ReadonlySet<string>;
  anchorTaskKey?: string;
}) {
  const format = useFormats();
  const [highlight, setHighlight] = useState("");
  const wait = tasks.filter((task) => task.group === "waiting");
  const review = tasks.filter((task) => task.group === "review");
  const reviewWait = oldestWait(review);
  const reviewBuckets = [
    { label: "today", lastMinute: 1439 },
    { label: "1–3 d", lastMinute: 5759 },
    { label: "4–7 d", lastMinute: 11519 },
    { label: "older", lastMinute: Infinity },
  ]
    .map(({ label, lastMinute }, index, buckets) => ({
      label,
      count: review.filter(
        ({ minutes }) =>
          minutes !== undefined &&
          minutes > (buckets[index - 1]?.lastMinute ?? -1) &&
          minutes <= lastMinute,
      ).length,
    }))
    .filter(({ count }) => count > 0);
  const workGroups = ["failed", "returned", "working", "planned"] as const;
  const atWork = tasks.filter(
    (task) =>
      task.group === "waiting" ||
      workGroups.some((group) => task.group === group),
  );
  const done = tasks.filter((task) => task.group === "done");
  const canceled = tasks.filter((task) => task.group === "canceled");
  const accepted = done.filter((task) => task.status === "accepted").length;
  const delivered = done.filter((task) => task.status === "delivered").length;
  const declined = done.filter((task) => task.status === "declined").length;
  const other = done.length - accepted - delivered - declined;
  const settledWords = [
    delivered ? String(delivered) + " delivered" : "",
    declined ? String(declined) + " declined" : "",
    other ? String(other) + " finished" : "",
  ]
    .filter(Boolean)
    .join(" · ");
  const canceledReasons = [...new Set(canceled.map((task) => task.reason))]
    .map(
      (reason) =>
        String(canceled.filter((task) => task.reason === reason).length) +
        " · " +
        reason,
    )
    .join(" / ");
  const agents = [...new Set(atWork.map((task) => task.agent))].sort((a, b) =>
    format.compare(a, b),
  );
  const idle = agentNames
    .filter(
      (name) =>
        !allTasks.some(
          (task) =>
            task.agent === name &&
            (task.group === "waiting" ||
              workGroups.some((group) => task.group === group)),
        ),
    )
    .sort((a, b) => format.compare(a, b));
  const goalName = (id?: string) =>
    id ? (goalRecords?.[id]?.name ?? id) : "Unfiled";
  const goals = [...new Set(atWork.map((task) => task.goal))].sort((a, b) =>
    a === undefined
      ? 1
      : b === undefined
        ? -1
        : format.compare(goalName(a), goalName(b)),
  );
  const reveal = (records: Task[]) =>
    records.some(({ key }) => key === anchorTaskKey || key === active);
  const tone = (task: Task) =>
    isWaitingOnReader(task, currentReader, currentReaderId)
      ? "attention"
      : stylesFor[task.status].tone;

  function taskButton(task: Task, onFocus: () => void) {
    return {
      "data-task-anchor": task.key,
      "data-unseen": unseen?.has(task.key) || undefined,
      "data-active": active === task.key || undefined,
      "aria-current": active === task.key || undefined,
      onFocus,
      onClick: (event: { currentTarget: HTMLElement }) => {
        open(task.key, event.currentTarget);
      },
    } as const;
  }

  function stateAndAge(task: Task) {
    return (
      <span className={shelves.cardFoot}>
        <Dot
          word={
            task.group === "waiting"
              ? "Waiting"
              : statusWord(task, currentReader, currentReaderId)
          }
          tone={tone(task)}
        />
        {task.age && (
          <small>
            <bdi>{task.age}</bdi>
          </small>
        )}
      </span>
    );
  }

  function taskStrips(records: Task[], inRack: boolean) {
    return records.map((task) => (
      <button
        key={task.key}
        type="button"
        className={shelves.strip}
        data-state={task.status}
        {...taskButton(task, () => {
          setHighlight(inRack ? task.agent : "");
        })}
      >
        <span className={shelves.stripTitle}>
          <TaskMark task={task} />
          <strong dir="auto">{task.title}</strong>
          {unseen?.has(task.key) && (
            <VisuallyHidden>Changed since you looked.</VisuallyHidden>
          )}
        </span>
        {task.status !== "quiet" && (
          <span className={shelves.stripReason} dir="auto">
            {task.reason}
          </span>
        )}
        {!inRack && <CardAgent name={task.agent} info={task.agentInfo} />}
        {stateAndAge(task)}
      </button>
    ));
  }

  function racks(records: Task[]) {
    return (
      <div
        className={css.racks}
        data-compact={agents.length > 8 || phone || undefined}
      >
        {agents.map((agent) => {
          const assigned = records.filter((task) => task.agent === agent);
          const [lead] = assigned;
          if (!lead) return null;
          const agentTasks = allTasks.filter((task) => task.agent === agent);
          // Agents of one name share a rack, so it shows a tool only if all run on it.
          const oneTool = agentTasks.every(
            (task) => task.agentInfo?.harness === lead.agentInfo?.harness,
          );
          const context =
            groupBy === "goal"
              ? agentTasks.filter((task) => task.goal === lead.goal)
              : agentTasks;
          const checkpoints = context
            .flatMap((task) => {
              const checkpoint = task.checkpoint;
              return checkpoint ? [checkpoint] : [];
            })
            .sort((a, b) => a.updatedMinutes - b.updatedMinutes);
          const latest = checkpoints[0];
          const sponsor = lead.sponsor;
          const planned = assigned.filter((task) => task.group === "planned");
          const firstHidden = planned[3];
          const started = workGroups
            .filter((group) => group !== "planned")
            .flatMap((group) =>
              assigned.filter((task) => task.group === group),
            );
          return (
            <Card
              key={agent}
              size="tight"
              className={css.rack}
              onFocus={() => {
                setHighlight(agent);
              }}
              data-linked={highlight === agent || undefined}
            >
              <ShelfFold
                initiallyOpen={agents.length <= 8 && !phone}
                reveal={reveal(assigned)}
                label={
                  <span className={shelves.rackHead}>
                    <span className={shelves.rackIdentity}>
                      <CardAgent
                        name={agent}
                        info={{
                          ...lead.agentInfo,
                          harness: oneTool
                            ? lead.agentInfo?.harness
                            : undefined,
                        }}
                      />
                      <span className={shelves.sponsor}>
                        <Face name={sponsor} size="sm" /> {sponsor}
                      </span>
                      <span>
                        {shelfRackStatus(
                          agentTasks,
                          currentReader,
                          currentReaderId,
                        )}
                      </span>
                    </span>
                    {latest && (
                      <span className={shelves.checkpoint}>
                        <span title={latest.headline}>{latest.headline}</span>
                        <small title={latest.elapsed + " elapsed"}>
                          <VisuallyHidden>Elapsed </VisuallyHidden>
                          <bdi>{latest.elapsed}</bdi> ·{" "}
                          <bdi>{latest.updatedAge} ago</bdi>
                        </small>
                      </span>
                    )}
                    <span className={shelves.planned}>
                      {planned.length} planned
                    </span>
                  </span>
                }
              >
                {taskStrips(started, true)}
                {taskStrips(planned.slice(0, 3), true)}
                {firstHidden && (
                  <ShelfFold
                    label={"+" + String(planned.length - 3) + " more"}
                    leading={<TaskMark task={firstHidden} />}
                    reveal={reveal(planned.slice(3))}
                  >
                    {taskStrips(planned.slice(3), true)}
                  </ShelfFold>
                )}
              </ShelfFold>
            </Card>
          );
        })}
      </div>
    );
  }

  return (
    <div
      className={String(css.board) + " " + String(shelves.board)}
      data-phone={phone || undefined}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget))
          setHighlight("");
      }}
    >
      {wait.length > 0 && (
        <section className={css.band} aria-labelledby="task-waiting">
          <h2 id="task-waiting">
            Waiting on people <small>{wait.length}</small>
          </h2>
          <div className={css.faceRail}>
            {[
              ...new Set(
                wait.map((task) =>
                  isWaitingOnReader(task, currentReader, currentReaderId)
                    ? currentReader
                    : (task.waiter ?? currentReader),
                ),
              ),
            ].map((name) => (
              <div key={name} className={css.faceLane}>
                <div className={css.faceLabel}>
                  <Face name={name} size="md" />
                  <strong>{name === currentReader ? "You" : name}</strong>
                </div>
                {wait
                  .filter(
                    (task) =>
                      (isWaitingOnReader(task, currentReader, currentReaderId)
                        ? currentReader
                        : (task.waiter ?? currentReader)) === name,
                  )
                  .map((task) => (
                    <Card
                      key={task.key}
                      size="tight"
                      render={<button type="button" />}
                      className={
                        String(css.waitingCard) +
                        " " +
                        String(shelves.waitingCard)
                      }
                      data-linked={highlight === task.agent || undefined}
                      {...taskButton(task, () => {
                        setHighlight(task.agent);
                      })}
                    >
                      <span
                        className={
                          String(css.waitingQuestion) +
                          " " +
                          String(shelves.question)
                        }
                      >
                        <ShelfQuestion words={task.ask ?? task.reason} />
                        {unseen?.has(task.key) && (
                          <VisuallyHidden>
                            Changed since you looked.
                          </VisuallyHidden>
                        )}
                      </span>
                      <CardAgent name={task.agent} info={task.agentInfo} />
                      {stateAndAge(task)}
                    </Card>
                  ))}
              </div>
            ))}
          </div>
        </section>
      )}
      {review.length > 0 && (
        <section className={css.band} aria-labelledby="task-review">
          <h2 id="task-review">
            To review <small>{review.length}</small>
            {reviewWait && <small>· {reviewWait}</small>}
          </h2>
          {reviewBuckets.length > 0 && (
            <div className={shelves.reviewAges}>
              {phone && (
                <div className={shelves.reviewBar} aria-hidden="true">
                  {reviewBuckets.map(({ label, count }) => (
                    <span key={label} style={{ flexGrow: count }} />
                  ))}
                </div>
              )}
              <div className={shelves.reviewBuckets}>
                {reviewBuckets.map(({ label, count }, index) => (
                  <span key={label}>
                    {index > 0 && <span aria-hidden="true">· </span>}
                    {label} {count}
                  </span>
                ))}
              </div>
            </div>
          )}
          <div className={css.shelf}>
            {review.map((task) => (
              <Card
                key={task.key}
                size="tight"
                render={<button type="button" />}
                className={
                  String(css.coverCard) + " " + String(shelves.reviewCard)
                }
                {...taskButton(task, () => {
                  setHighlight("");
                })}
              >
                <ShelfReviewCover task={task} />
                <span className={shelves.reviewCopy}>
                  <strong>{task.title}</strong>
                  <span>{task.reason}</span>
                  {unseen?.has(task.key) && (
                    <VisuallyHidden>Changed since you looked.</VisuallyHidden>
                  )}
                </span>
                {stateAndAge(task)}
              </Card>
            ))}
          </div>
        </section>
      )}
      {(agents.length > 0 || idle.length > 0) && (
        <section className={css.band} aria-labelledby="task-agents">
          <h2 id="task-agents">
            Agents at work <small>{agents.length}</small>
          </h2>
          {groupBy === "goal"
            ? goals.map((goal) => (
                <div key={goal ?? "unfiled"} className={shelves.goalRacks}>
                  <ShelfGoal
                    goal={goal ? goalRecords?.[goal] : undefined}
                    name={goalName(goal)}
                    phone={phone}
                  />
                  {racks(atWork.filter((task) => task.goal === goal))}
                </div>
              ))
            : racks(atWork)}
          {idle.length > 0 && (
            <div className={shelves.idle}>
              <span>
                {idle.length} {idle.length === 1 ? "idle agent" : "idle agents"}{" "}
                ·
              </span>
              {idle.map((name) => (
                <CardAgent key={name} name={name} />
              ))}
            </div>
          )}
        </section>
      )}
      {(done.length > 0 || canceled.length > 0) && (
        <section className={css.band} aria-labelledby="task-done">
          <h2 id="task-done">Done this week</h2>
          <div className={css.settled}>
            <div>
              <b>{accepted}</b> accepted
            </div>
            <div>
              <b>{done.length - accepted}</b> other finished
              {settledWords && <small>{settledWords}</small>}
            </div>
            <div>
              <b>{canceled.length}</b> canceled
              {canceledReasons && <small>{canceledReasons}</small>}
            </div>
          </div>
          {done[0] && (
            <ShelfFold
              label="Finished tasks"
              leading={<TaskMark task={done[0]} />}
              reveal={reveal(done)}
            >
              {taskStrips(done, false)}
            </ShelfFold>
          )}
          {canceled[0] && (
            <ShelfFold
              label="Canceled tasks"
              leading={<TaskMark task={canceled[0]} />}
              reveal={reveal(canceled)}
            >
              {taskStrips(canceled, false)}
            </ShelfFold>
          )}
        </section>
      )}
    </div>
  );
}

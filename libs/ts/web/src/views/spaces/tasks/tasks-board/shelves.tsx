"use client";

import { useLocale, useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Card } from "@lorebay/ui/card";
import { CheckPip, type CheckPipState } from "@lorebay/ui/check-pips";
import { Meter, MeterIndicator, MeterTrack } from "@lorebay/ui/meter";
import type { Translate } from "@lorebay/ui/messages";
import { personLabel } from "@lorebay/ui/person-label";
import { StatusLabel, type StatusState } from "@lorebay/ui/status-label";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import { taskActorKey } from "../tasks-list/tasks-list-model";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useState } from "react";
import { money } from "../../goals/goal-page/goal-model";
import { FileThumbnail } from "@lorebay/ui/file-thumbnail";
import { Dot, Face } from "@lorebay/ui/space-list";
import { resultKind, type Task } from "../tasks-list/tasks-list-model";
import {
  localizedStatus,
  oldestWait,
  isWaitingOnReader,
  stylesFor,
  TaskMark,
  taskStatusLabel,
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

function shelfRackStatus(
  t: Translate,
  tasks: Task[],
  reader: string,
  readerId?: string,
) {
  const waiting = tasks.filter((task) => task.group === "waiting");
  const ownRequest = waiting.find((task) =>
    isWaitingOnReader(task, reader, readerId),
  );
  if (ownRequest) return localizedStatus(t, ownRequest, reader, readerId);

  const latest = [...tasks]
    .filter((task) => task.minutes !== undefined)
    .sort((a, b) => (a.minutes ?? Infinity) - (b.minutes ?? Infinity))[0];
  if (latest?.status === "failed") return taskStatusLabel(t, "failed");

  const quiet = tasks.find((task) => task.status === "quiet");
  if (quiet) return quiet.reason;
  if (waiting[0]) return localizedStatus(t, waiting[0], reader, readerId);
  if (tasks.some((task) => task.status === "working"))
    return taskStatusLabel(t, "working");
  return latest?.age
    ? t("web.taskBoard.board.shelves.idleAge", { age: latest.age })
    : t("web.taskBoard.board.shelves.idle");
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
  const t = useTranslations();
  const format = useFormats();
  if (!goal) return <h3 className={shelves.goalName}>{name}</h3>;
  const failed = goal.checks.find((check) => check.state === "failed");
  const budget = !phone && "budget" in goal ? goal.budget : undefined;
  const today = goal.pace ?? 0;
  const due = goal.due ?? t("web.taskBoard.board.shelves.theDeadline");

  return (
    <header className={shelves.goalGlyph}>
      <h3 className={shelves.goalName}>
        <a href={goal.href}>{goal.name}</a>
      </h3>
      <div className={shelves.goalFacts}>
        <span className={shelves.goalHealth}>
          <StatusLabel object="goal" state={goal.state} />
          {failed && (
            <span>
              {t.rich("web.taskBoard.board.shelves.checkFailed", {
                key: failed.key,
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          )}
        </span>
        <span className={shelves.goalChecks}>
          {goal.checks.map((check) => (
            <CheckPip key={check.key} state={check.state} size="md" />
          ))}
          <span>
            {t.rich("web.taskBoard.board.shelves.checks", {
              passed: goal.passed,
              total: goal.total,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        </span>
        {budget && (
          <div className={shelves.goalBudget}>
            <span>
              {t.rich("web.taskBoard.board.shelves.spend", {
                used: money(locale, budget.used),
                cap: money(locale, budget.cap),
                v: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
            <div className={shelves.goalSpend}>
              <Meter
                className={shelves.spendMeter}
                aria-label={t("web.taskBoard.board.shelves.budgetSpent")}
                aria-valuetext={t("web.taskBoard.board.shelves.budgetValue", {
                  used: money(locale, budget.used),
                  cap: money(locale, budget.cap),
                })}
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
                  aria-label={t("web.taskBoard.board.shelves.todayAria", {
                    percent: format.percent(today),
                    due,
                  })}
                />
                <TooltipContent>
                  {t("web.taskBoard.board.shelves.todayTooltip", {
                    percent: format.percent(today),
                    due,
                  })}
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
  const t = useTranslations();
  const format = useFormats();
  const [highlight, setHighlight] = useState("");
  const wait = tasks.filter((task) => task.group === "waiting");
  const review = tasks.filter((task) => task.group === "review");
  const reviewWait = oldestWait(review, { t, format });
  const reviewBuckets = (
    [
      { bucket: "today", lastMinute: 1439 },
      { bucket: "short", lastMinute: 5759 },
      { bucket: "week", lastMinute: 11519 },
      { bucket: "older", lastMinute: Infinity },
    ] as const
  )
    .map(({ bucket, lastMinute }, index, buckets) => ({
      bucket,
      label: t("web.taskBoard.board.shelves.bucketLabel", { bucket }),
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
  const settledWords = format.list(
    [
      delivered
        ? t("web.taskBoard.board.shelves.deliveredCount", { count: delivered })
        : "",
      declined
        ? t("web.taskBoard.board.shelves.declinedCount", { count: declined })
        : "",
      other
        ? t("web.taskBoard.board.shelves.finishedCount", { count: other })
        : "",
    ].filter(Boolean),
    "dot",
  );
  const canceledReasons = [...new Set(canceled.map((task) => task.reason))]
    .map((reason) =>
      t("web.taskBoard.board.shelves.reasonCount", {
        count: canceled.filter((task) => task.reason === reason).length,
        reason,
      }),
    )
    .join(" / ");
  const agents = [
    ...new Map(atWork.map((task) => [taskActorKey(task), task.agent])),
  ].sort((a, b) => format.compare(a[1], b[1]));
  const workingAgentCount = new Set(
    atWork.filter(({ status }) => status !== "quiet").map(taskActorKey),
  ).size;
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
    id ? (goalRecords?.[id]?.name ?? id) : t("web.tasks.list.unfiled");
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
              ? t("web.taskBoard.board.shelves.waiting")
              : localizedStatus(t, task, currentReader, currentReaderId)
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
            <VisuallyHidden>
              {t("web.taskBoard.board.changedSinceLookedPeriod")}
            </VisuallyHidden>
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
        {agents.map(([actorKey, agent]) => {
          const assigned = records.filter(
            (task) => taskActorKey(task) === actorKey,
          );
          const [lead] = assigned;
          if (!lead) return null;
          const agentTasks = allTasks.filter(
            (task) => taskActorKey(task) === actorKey,
          );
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
              key={actorKey}
              size="tight"
              className={css.rack}
              onFocus={() => {
                setHighlight(actorKey);
              }}
              data-linked={highlight === actorKey || undefined}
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
                        <Face name={sponsor} size="sm" />{" "}
                        {personLabel(t, {
                          name: sponsor,
                          former: lead.sponsorFormer,
                        })}
                      </span>
                      <span>
                        {shelfRackStatus(
                          t,
                          agentTasks,
                          currentReader,
                          currentReaderId,
                        )}
                      </span>
                    </span>
                    {latest && (
                      <span className={shelves.checkpoint}>
                        <span dir="auto" title={latest.headline}>
                          {latest.headline}
                        </span>
                        <small
                          title={t("web.taskBoard.board.shelves.elapsedTitle", {
                            elapsed: latest.elapsed,
                          })}
                        >
                          {t.rich(
                            "web.taskBoard.board.shelves.checkpointTime",
                            {
                              elapsed: latest.elapsed,
                              updated: latest.updatedAge,
                              sr: (chunks) => (
                                <VisuallyHidden>{chunks}</VisuallyHidden>
                              ),
                              b: (chunks) => <bdi>{chunks}</bdi>,
                            },
                          )}
                        </small>
                      </span>
                    )}
                    <span className={shelves.planned}>
                      {t("web.tasks.list.plannedCount", {
                        count: planned.length,
                      })}
                    </span>
                  </span>
                }
              >
                {taskStrips(started, true)}
                {taskStrips(planned.slice(0, 3), true)}
                {firstHidden && (
                  <ShelfFold
                    label={t("web.taskBoard.board.shelves.morePlanned", {
                      count: planned.length - 3,
                    })}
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
            {t.rich("web.taskBoard.board.shelves.waitingHeading", {
              count: wait.length,
              s: (chunks) => <small>{chunks}</small>,
            })}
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
                  <strong>
                    {name === currentReader
                      ? t("web.taskBoard.board.you")
                      : name}
                  </strong>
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
                      data-linked={
                        highlight === taskActorKey(task) || undefined
                      }
                      {...taskButton(task, () => {
                        setHighlight(taskActorKey(task));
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
                            {t("web.taskBoard.board.changedSinceLookedPeriod")}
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
            {t.rich("web.taskBoard.board.shelves.reviewHeading", {
              count: review.length,
              s: (chunks) => <small>{chunks}</small>,
            })}
            {reviewWait && <small>· {reviewWait}</small>}
          </h2>
          {reviewBuckets.length > 0 && (
            <div className={shelves.reviewAges}>
              {phone && (
                <div className={shelves.reviewBar} aria-hidden="true">
                  {reviewBuckets.map(({ bucket, count }) => (
                    <span key={bucket} style={{ flexGrow: count }} />
                  ))}
                </div>
              )}
              <div className={shelves.reviewBuckets}>
                {reviewBuckets.map(({ bucket, label, count }, index) => (
                  <span key={bucket}>
                    {index > 0 && <span aria-hidden="true">· </span>}
                    {t("web.taskBoard.board.shelves.bucketCount", {
                      label,
                      count,
                    })}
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
                    <VisuallyHidden>
                      {t("web.taskBoard.board.changedSinceLookedPeriod")}
                    </VisuallyHidden>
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
            {t.rich("web.taskBoard.board.shelves.agentsHeading", {
              count: workingAgentCount,
              s: (chunks) => <small>{chunks}</small>,
            })}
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
                {t("web.taskBoard.board.shelves.idleAgents", {
                  count: idle.length,
                })}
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
          <h2 id="task-done">{t("web.taskBoard.board.shelves.doneHeading")}</h2>
          <div className={css.settled}>
            <div>
              {t.rich("web.taskBoard.board.shelves.acceptedStat", {
                count: accepted,
                b: (chunks) => <b>{chunks}</b>,
              })}
            </div>
            <div>
              {t.rich("web.taskBoard.board.shelves.otherFinishedStat", {
                count: done.length - accepted,
                b: (chunks) => <b>{chunks}</b>,
              })}
              {settledWords && <small>{settledWords}</small>}
            </div>
            <div>
              {t.rich("web.taskBoard.board.shelves.canceledStat", {
                count: canceled.length,
                b: (chunks) => <b>{chunks}</b>,
              })}
              {canceledReasons && <small>{canceledReasons}</small>}
            </div>
          </div>
          {done[0] && (
            <ShelfFold
              label={t("web.taskBoard.board.shelves.finishedTasks")}
              leading={<TaskMark task={done[0]} />}
              reveal={reveal(done)}
            >
              {taskStrips(done, false)}
            </ShelfFold>
          )}
          {canceled[0] && (
            <ShelfFold
              label={t("web.taskBoard.board.shelves.canceledTasks")}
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

import { RequestChip } from "@lorebay/ui/request-chip";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import { useState, type ReactNode } from "react";

import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { HealthFigure, type DirectorySpace } from "@lorebay/ui/space-card";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { CopyButton } from "@lorebay/ui/copy-button";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";

import css from "../widget-content/records.module.css";

import {
  healthWords,
  type HomeGoal,
  type HomeSpace,
  type OpenRecord,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
const pipWords = {
  passed: "passed",
  says: "claimed pass",
  failed: "failed",
  unchecked: "not checked",
  cleared: "cleared",
  frozen: "frozen",
  proposed: "proposed",
};
type CheckState = CheckPipState;

/** Worst first. `undefined` keeps a goal with no health yet out of the counts. */
const healths = new Map<string, DirectorySpace["goals"][number] | undefined>([
  ["off", "off-track"],
  ["blocked", "blocked"],
  ["risk", "at-risk"],
  ["missing", "update-missing"],
  ["on", "on-track"],
  ["noagent", undefined],
  ["proposed", "proposed"],
]);

function worstGoal(goals: readonly HomeGoal[]) {
  for (const state of healths.keys()) {
    const goal = goals.find((entry) => entry.state === state);
    if (goal) return goal;
  }
  return goals[0];
}

function DateLeft({ due, day }: { due?: string; day: string }) {
  if (!due) return null;
  const days = Math.round((Date.parse(due) - Date.parse(day)) / 86_400_000);
  if (!Number.isFinite(days)) return <span>{due}</span>;
  if (!days) return <span>Due today</span>;
  const absolute = Math.abs(days);
  return (
    <span>
      {absolute} {absolute === 1 ? "day" : "days"}{" "}
      {days > 0 ? "left" : "overdue"}
    </span>
  );
}

function DotWord({ state, children }: { state: string; children: ReactNode }) {
  return (
    <span className={css.dotWord} data-state={state}>
      <i aria-hidden="true" />
      {children}
    </span>
  );
}

function checkStates(goal: HomeGoal): readonly CheckState[] {
  return Array.from({ length: goal.total }, (_, index) => {
    const state = goal.checks?.[index]?.state;
    const value = state;
    return value && Object.hasOwn(pipWords, value)
      ? (value as CheckState)
      : index < goal.passed
        ? "passed"
        : "unchecked";
  });
}

function CopyGoalPrompt({ prompt }: { prompt: string }) {
  const [failed, setFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <>
      <CopyButton
        text={prompt}
        label="Copy goal prompt"
        persistFailure
        failureAnnouncement=""
        onClick={() => {
          setFailed(false);
        }}
        onResult={(result) => {
          if (result === "failed") setManualAttempt((attempt) => attempt + 1);
          setFailed(result === "failed");
        }}
      />
      {failed && (
        <ManualCopy
          key={manualAttempt}
          value={prompt}
          label="Goal prompt to copy by hand"
        />
      )}
    </>
  );
}

export function HomeGoals({
  goals,
  spaces,
  day,
  onOpen,
  limit = 3,
  current = false,
  detail = false,
  history = false,
  phone = false,
  requests = [],
  variant,
}: {
  current?: boolean;
  detail?: boolean;
  history?: boolean;
  phone?: boolean;
  requests?: readonly WidgetRequest[];
  goals: readonly HomeGoal[];
  spaces: readonly HomeSpace[];
  day: string;
  onOpen?: OpenRecord;
  limit?: number;
  variant?: "check-progress";
}) {
  if (!goals.length)
    return (
      <p className={css.empty}>
        {variant === "check-progress"
          ? "No goals"
          : current
            ? "Nothing new since you looked"
            : "You own no goals yet"}
      </p>
    );
  const worst =
    phone && variant === "check-progress" ? worstGoal(goals) : undefined;
  const visibleGoals = (worst ? [worst] : goals).slice(0, limit);
  const list = (
    <ul
      className={css.goalList}
      data-phone={phone || undefined}
      data-variant={variant}
    >
      {visibleGoals.map((goal) => {
        const word = healthWords[goal.state] ?? "On track";
        const href = `${spaces.find(({ id }) => id === goal.space)?.href ?? "/spaces"}/goals/${goal.key}`;
        const states = checkStates(goal);
        const passed = states.filter((state) => state === "passed").length;
        const checksLabel = states
          .map(
            (state, index) => `Check ${String(index + 1)}: ${pipWords[state]}`,
          )
          .join("; ");
        const pending = requests.find(
          ({ target }) => target.objectKey === goal.key,
        );
        const weeks = !phone && history ? goal.history?.slice(-7) : undefined;
        const historyWords = weeks?.map(
          ({ label, health }) =>
            `${label}: ${(health && (healthWords[health] ?? health)) || "No report"}`,
        );
        const body = (
          <>
            {variant === "check-progress" && !phone && goal.owner && (
              <Avatar size="md" aria-label={goal.owner} role="img">
                <AvatarFallback>{Array.from(goal.owner)[0]}</AvatarFallback>
              </Avatar>
            )}
            <span className={css.goalText}>
              <strong dir="auto">{goal.name}</strong>
              <span className={css.goalFacts}>
                {variant !== "check-progress" && (
                  <DotWord state={goal.state}>{word}</DotWord>
                )}
                {variant !== "check-progress" && (
                  <DateLeft due={goal.due} day={day} />
                )}
                {detail && goal.reason && (
                  <span>
                    {goal.reason.replace(
                      /\b(Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{1,2})\b/gu,
                      "$1\u00A0$2",
                    )}
                  </span>
                )}
              </span>
            </span>
            {(states.length > 0 || weeks?.length) && (
              <span className={css.goalFigures}>
                {variant === "check-progress" && (
                  <DotWord state={goal.state}>{word}</DotWord>
                )}
                {states.length > 0 && (
                  <span
                    className={css.checkFigure}
                    role="img"
                    aria-label={`${String(passed)} of ${String(states.length)} checks passed. ${checksLabel}`}
                    title={checksLabel}
                  >
                    <span>
                      {passed} of {states.length}
                    </span>
                    <CheckPipsTrack
                      variant="pips"
                      name="Checks"
                      items={states.map((state, index) => ({
                        key: String(index + 1),
                        label: `Check ${String(index + 1)}: ${pipWords[state]}`,
                        state,
                      }))}
                    />
                  </span>
                )}
                {weeks && historyWords && (
                  <span
                    className={css.goalHistory}
                    role="img"
                    aria-label={`Goal health by week. ${historyWords.join(". ")}.`}
                  >
                    {weeks.map(({ id, health }) => (
                      <span
                        key={id}
                        className={css.historyMark}
                        aria-hidden="true"
                        data-health={health ?? "missing"}
                      />
                    ))}
                  </span>
                )}
              </span>
            )}
          </>
        );
        const Row = historyWords ? TooltipTrigger : "button";
        const control = onOpen ? (
          <Row
            type="button"
            className={css.goalRow}
            onClick={() => {
              onOpen(
                goal.name,
                [word, goal.reason].filter(Boolean).join(" · "),
                href,
              );
            }}
          >
            {body}
          </Row>
        ) : (
          <div className={css.goalRow}>{body}</div>
        );
        return (
          <li key={goal.key}>
            {historyWords && onOpen ? (
              <Tooltip>
                {control}
                <TooltipContent
                  className={css.historyWords}
                  align="end"
                  side="bottom"
                >
                  {historyWords.map((description) => (
                    <span key={description}>{description}</span>
                  ))}
                </TooltipContent>
              </Tooltip>
            ) : (
              control
            )}
            {detail && !goal.agent && goal.joinPrompt && onOpen && (
              <CopyGoalPrompt key={goal.joinPrompt} prompt={goal.joinPrompt} />
            )}
            {detail && pending && onOpen && (
              <button
                type="button"
                className={css.goalRequest}
                onClick={() => {
                  onOpen(
                    pending.question,
                    undefined,
                    `${href}?request=${pending.id}`,
                  );
                }}
              >
                <RequestChip kind={pending.kind} blocking={pending.blocking} />
              </button>
            )}
          </li>
        );
      })}
    </ul>
  );
  if (variant !== "check-progress") return list;
  return (
    <div className={css.goalsByHealth}>
      <HealthFigure
        mode="bar"
        goals={goals.flatMap(({ state }) => healths.get(state) ?? [])}
        total={goals.length}
      />
      {list}
    </div>
  );
}

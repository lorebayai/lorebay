import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { CheckPipsTrack, type CheckPipState } from "@lorebay/ui/check-pips";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { RequestChip } from "@lorebay/ui/request-chip";
import { HealthFigure, type DirectorySpace } from "@lorebay/ui/space-card";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import {
  healthWords,
  type HomeGoal,
  type HomeSpace,
  type OpenRecord,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
import { useState, type ReactNode } from "react";
import type { Translate } from "../../../../messages";
import css from "../widget-content/records.module.css";

type CheckState = CheckPipState;

const pipStates = new Set<string>([
  "passed",
  "says",
  "failed",
  "unchecked",
  "cleared",
  "frozen",
  "proposed",
]);

function pipWord(t: Translate, state: CheckState) {
  switch (state) {
    case "passed":
      return t("ui.homeWidgets.homeGoals.pipPassed");
    case "says":
      return t("ui.homeWidgets.homeGoals.pipSays");
    case "failed":
      return t("ui.homeWidgets.homeGoals.pipFailed");
    case "unchecked":
      return t("ui.homeWidgets.homeGoals.pipUnchecked");
    case "cleared":
      return t("ui.homeWidgets.homeGoals.pipCleared");
    case "frozen":
      return t("ui.homeWidgets.homeGoals.pipFrozen");
    case "proposed":
      return t("ui.homeWidgets.homeGoals.pipProposed");
  }
}

// A goal with no health yet isn't here, so only the total counts it.
const healths = new Map<string, DirectorySpace["goals"][number]>([
  ["off", "off-track"],
  ["blocked", "blocked"],
  ["risk", "at-risk"],
  ["missing", "update-missing"],
  ["on", "on-track"],
  ["proposed", "proposed"],
]);

function DateLeft({ due, day }: { due?: string; day: string }) {
  const t = useTranslations();
  if (!due) return null;
  const days = Math.round((Date.parse(due) - Date.parse(day)) / 86_400_000);
  if (!Number.isFinite(days)) return <span dir="auto">{due}</span>;
  if (!days) return <span>{t("ui.homeWidgets.homeGoals.dueToday")}</span>;
  const absolute = Math.abs(days);
  return (
    <span dir="auto">
      {t(
        days > 0
          ? "ui.homeWidgets.homeGoals.daysLeft"
          : "ui.homeWidgets.homeGoals.daysOverdue",
        { count: absolute },
      )}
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
    return state && pipStates.has(state)
      ? (state as CheckState)
      : index < goal.passed
        ? "passed"
        : "unchecked";
  });
}

function CopyGoalPrompt({ prompt }: { prompt: string }) {
  const t = useTranslations();
  const [failed, setFailed] = useState(false);
  const [manualAttempt, setManualAttempt] = useState(0);
  return (
    <>
      <CopyButton
        text={prompt}
        label={t("ui.homeWidgets.homeGoals.copyGoalPrompt")}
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
          label={t("ui.homeWidgets.homeGoals.goalPromptToCopy")}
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
  const t = useTranslations();
  const format = useFormats();
  const words = healthWords(t);
  if (!goals.length)
    return (
      <p className={css.empty}>
        {t(
          variant === "check-progress"
            ? "ui.homeWidgets.homeGoals.noGoals"
            : current
              ? "ui.homeWidgets.homeGoals.nothingNew"
              : "ui.homeWidgets.homeGoals.ownNoGoals",
        )}
      </p>
    );
  const visibleGoals = goals.slice(0, limit);
  const list = (
    <ul
      className={css.goalList}
      data-phone={phone || undefined}
      data-variant={variant}
    >
      {visibleGoals.map((goal) => {
        const word = words[goal.state] ?? words.on ?? goal.state;
        const href = `${spaces.find(({ id }) => id === goal.space)?.href ?? "/spaces"}/goals/${goal.key}`;
        const states = checkStates(goal);
        const passed = states.filter((state) => state === "passed").length;
        const checksLabel = format.list(
          states.map((state, index) =>
            t("ui.homeWidgets.homeGoals.checkState", {
              number: index + 1,
              state: pipWord(t, state),
            }),
          ),
          "comma",
        );
        const pending = requests.find(
          ({ target }) => target.objectKey === goal.key,
        );
        const weeks = !phone && history ? goal.history?.slice(-7) : undefined;
        const historyWords = weeks?.map(({ label, health }) =>
          t("ui.homeWidgets.homeGoals.historyEntry", {
            label,
            health:
              (health && (words[health] ?? health)) ||
              t("ui.homeWidgets.homeGoals.noReport"),
          }),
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
                {detail && goal.reason && <span dir="auto">{goal.reason}</span>}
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
                    aria-label={t(
                      "ui.homeWidgets.homeGoals.checksPassedSummary",
                      {
                        passed,
                        total: states.length,
                        checks: checksLabel,
                      },
                    )}
                    title={checksLabel}
                  >
                    <span>
                      <bdi>
                        {t("ui.homeWidgets.homeGoals.checksFraction", {
                          passed,
                          total: states.length,
                        })}
                      </bdi>
                    </span>
                    <CheckPipsTrack
                      variant="pips"
                      name={t("ui.homeWidgets.homeGoals.checksLabel")}
                      items={states.map((state, index) => ({
                        key: String(index + 1),
                        label: t("ui.homeWidgets.homeGoals.checkState", {
                          number: index + 1,
                          state: pipWord(t, state),
                        }),
                        state,
                      }))}
                    />
                  </span>
                )}
                {weeks && historyWords && (
                  <span
                    className={css.goalHistory}
                    role="img"
                    aria-label={t("ui.homeWidgets.homeGoals.goalHealthByWeek", {
                      history: format.list(historyWords, "comma"),
                    })}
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
                goal.reason
                  ? t("ui.homeWidgets.homeGoals.openSummary", {
                      state: word,
                      reason: goal.reason,
                    })
                  : word,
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
          <li key={goal.key} data-goal-key={goal.key}>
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

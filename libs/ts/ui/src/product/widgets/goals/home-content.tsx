import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import {
  CheckPipsBar,
  CheckPipsTrack,
  type CheckPipState,
} from "@lorebay/ui/check-pips";
import { CopyButton } from "@lorebay/ui/copy-button";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { RequestChip } from "@lorebay/ui/request-chip";
import { HealthFigure, type DirectorySpace } from "@lorebay/ui/space-card";
import { StateChip, type StateChipTone } from "@lorebay/ui/state-chip";
import { personInitials } from "@lorebay/ui/person-initials";
import { Tooltip, TooltipContent, TooltipTrigger } from "@lorebay/ui/tooltip";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  healthWords,
  type HomeGoal,
  type HomeSpace,
  type OpenRecord,
  type WidgetRequest,
} from "@lorebay/ui/widget-content";
import {
  Check,
  CircleDashed,
  CircleHelp,
  Pause,
  TriangleAlert,
  X,
  type LucideIcon,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import type { Translate } from "../../../../messages";
import { Icon } from "../../../icon";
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

const phoneStates = new Map<string, [StateChipTone, LucideIcon]>([
  ["off", ["off", X]],
  ["blocked", ["off", Pause]],
  ["risk", ["risk", TriangleAlert]],
  ["missing", ["risk", CircleHelp]],
  ["on", ["on", Check]],
  ["achieved", ["on", Check]],
  ["proposed", ["neutral", CircleDashed]],
  ["noagent", ["neutral", CircleDashed]],
]);

function PhoneState({ state, word }: { state: string; word: string }) {
  const [tone, icon] = phoneStates.get(state) ?? [];
  return (
    <StateChip
      appearance="plain"
      tone={tone}
      leading={icon && <Icon icon={icon} />}
    >
      {word}
    </StateChip>
  );
}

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

function firstName(name: string) {
  return personFirstName(name);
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
  featureFirst = false,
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
  featureFirst?: boolean;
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
      data-feature-first={featureFirst || undefined}
    >
      {visibleGoals.map((goal, index) => {
        const word =
          goal.state === "unrated"
            ? undefined
            : (words[goal.state] ?? goal.state);
        const href = `${spaces.find(({ id }) => id === goal.space)?.href ?? "/spaces"}/goals/${goal.key}`;
        const states = goal.checks ? checkStates(goal) : undefined;
        const passed = states
          ? states.filter((state) => state === "passed").length
          : goal.passed;
        const total = states ? states.length : goal.total;
        const checksLabel = states
          ? format.list(
              states.map((state, index) =>
                t("ui.homeWidgets.homeGoals.checkState", {
                  number: index + 1,
                  state: pipWord(t, state),
                }),
              ),
              "comma",
            )
          : "";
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
        const showWord = variant === "check-progress" && Boolean(word);
        const showChecks = total > 0;
        const phoneLine = goal.reason ? (
          <span dir="auto">{goal.reason}</span>
        ) : (
          variant !== "check-progress" &&
          goal.due && <DateLeft due={goal.due} day={day} />
        );
        const shortDue = goal.due
          ? Number.isFinite(Date.parse(goal.due))
            ? format.monthDay(goal.due)
            : goal.due
          : undefined;
        const hasFailure =
          goal.state === "off" ||
          goal.state === "blocked" ||
          Boolean(states?.includes("failed"));
        const needsAttention =
          hasFailure || goal.state === "risk" || goal.state === "missing";
        const isFeatured = featureFirst && index === 0 && !phone;
        const isCompactSecondary = featureFirst && index > 0 && !phone;
        const isHomeSummary = !phone && !detail && variant !== "check-progress";
        const body = phone ? (
          <>
            <span className={css.goalText}>
              <strong dir="auto">{goal.name}</strong>
              {phoneLine && <span className={css.goalFacts}>{phoneLine}</span>}
            </span>
            {word && <PhoneState state={goal.state} word={word} />}
          </>
        ) : isFeatured ? (
          <>
            <span className={css.goalTop}>
              <span className={css.goalTopLead}>
                <strong dir="auto">{goal.name}</strong>
                {word && <DotWord state={goal.state}>{word}</DotWord>}
              </span>
              {shortDue && (
                <span className={css.goalDue} dir="auto">
                  {shortDue}
                </span>
              )}
            </span>
            {showChecks &&
              (states ? (
                <span
                  className={css.checkFigure}
                  role="img"
                  aria-label={t(
                    "ui.homeWidgets.homeGoals.checksPassedSummary",
                    {
                      passed,
                      total,
                      checks: checksLabel,
                    },
                  )}
                  title={checksLabel}
                >
                  <span className={css.checkCountLine}>
                    <bdi className={css.checkCountNumber}>
                      {t("ui.homeWidgets.homeGoals.checksFraction", {
                        passed,
                        total,
                      })}
                    </bdi>
                    <span className={css.checkUnit}>
                      {t("ui.homeWidgets.homeGoals.checksPassedUnit", {
                        total,
                      })}
                    </span>
                  </span>
                  <CheckPipsBar states={states} aria-hidden />
                </span>
              ) : (
                <span className={css.checkFigure}>
                  <span className={css.checkCountLine}>
                    <bdi className={css.checkCountNumber}>
                      {t("ui.homeWidgets.homeGoals.checksFraction", {
                        passed,
                        total,
                      })}
                    </bdi>
                    <span className={css.checkUnit}>
                      {t("ui.homeWidgets.homeGoals.checksPassedUnit", {
                        total,
                      })}
                    </span>
                  </span>
                </span>
              ))}
            {hasFailure && goal.reason && (
              <span className={css.goalFailedLine} dir="auto">
                <i aria-hidden="true" />
                <span>{goal.reason}</span>
              </span>
            )}
          </>
        ) : isCompactSecondary ? (
          <span className={css.goalSecondaryRow}>
            <span className={css.goalSecondaryLead}>
              <strong dir="auto">{goal.name}</strong>
              {needsAttention && word && (
                <DotWord state={goal.state}>{word}</DotWord>
              )}
            </span>
            {showChecks &&
              (states ? (
                <span
                  className={css.checkFigure}
                  role="img"
                  aria-label={t(
                    "ui.homeWidgets.homeGoals.checksPassedSummary",
                    {
                      passed,
                      total,
                      checks: checksLabel,
                    },
                  )}
                  title={checksLabel}
                >
                  <CheckPipsTrack
                    variant="pips"
                    name={t("ui.homeWidgets.homeGoals.checksLabel")}
                    items={states.map((state, pipIndex) => ({
                      key: String(pipIndex + 1),
                      label: t("ui.homeWidgets.homeGoals.checkState", {
                        number: pipIndex + 1,
                        state: pipWord(t, state),
                      }),
                      state,
                    }))}
                  />
                  <span className={css.checkFractionSmall}>
                    <bdi>
                      {t("ui.homeWidgets.homeGoals.checksFraction", {
                        passed,
                        total,
                      })}
                    </bdi>
                  </span>
                </span>
              ) : (
                <span className={css.checkFractionSmall}>
                  <bdi>
                    {t("ui.homeWidgets.homeGoals.checksFraction", {
                      passed,
                      total,
                    })}
                  </bdi>
                </span>
              ))}
          </span>
        ) : isHomeSummary ? (
          <>
            <span className={css.goalTop}>
              <span className={css.goalTopLead}>
                <strong dir="auto">{goal.name}</strong>
                {goal.state !== "on" && word && (
                  <DotWord state={goal.state}>{word}</DotWord>
                )}
              </span>
              {shortDue && (
                <span className={css.goalDue} dir="auto">
                  {shortDue}
                </span>
              )}
            </span>
            {showChecks &&
              (states ? (
                <span
                  className={css.checkBarRow}
                  role="img"
                  aria-label={t(
                    "ui.homeWidgets.homeGoals.checksPassedSummary",
                    {
                      passed,
                      total,
                      checks: checksLabel,
                    },
                  )}
                  title={checksLabel}
                >
                  <CheckPipsBar states={states} aria-hidden />
                  <span className={css.checkFractionSmall}>
                    <bdi>
                      {t("ui.homeWidgets.homeGoals.checksFraction", {
                        passed,
                        total,
                      })}
                    </bdi>
                  </span>
                </span>
              ) : (
                <span className={css.checkFractionSmall}>
                  <bdi>
                    {t("ui.homeWidgets.homeGoals.checksPassedSummary", {
                      passed,
                      total,
                      checks: "",
                    }).trim()}
                  </bdi>
                </span>
              ))}
          </>
        ) : (
          <>
            {variant === "check-progress" && detail && goal.owner && (
              <span className={css.goalOwner} title={goal.owner}>
                <Avatar size="md" aria-hidden="true">
                  <AvatarFallback>
                    {personInitials(goal.owner, 1)}
                  </AvatarFallback>
                </Avatar>
                <span aria-hidden="true">
                  <bdi>{firstName(goal.owner)}</bdi>
                </span>
                <VisuallyHidden>
                  <bdi>{goal.owner}</bdi>
                </VisuallyHidden>
              </span>
            )}
            <span className={css.goalText}>
              <strong dir="auto">{goal.name}</strong>
              <span className={css.goalFacts}>
                {variant !== "check-progress" && word && (
                  <DotWord state={goal.state}>{word}</DotWord>
                )}
                {variant !== "check-progress" && (
                  <DateLeft due={goal.due} day={day} />
                )}
                {(detail || variant === "check-progress") && goal.reason && (
                  <span dir="auto">{goal.reason}</span>
                )}
              </span>
            </span>
            {(showWord || showChecks || weeks?.length) && (
              <span className={css.goalFigures}>
                {showWord && word && (
                  <DotWord state={goal.state}>{word}</DotWord>
                )}
                {showChecks &&
                  (states ? (
                    <span
                      className={css.checkFigure}
                      role="img"
                      aria-label={t(
                        "ui.homeWidgets.homeGoals.checksPassedSummary",
                        {
                          passed,
                          total,
                          checks: checksLabel,
                        },
                      )}
                      title={checksLabel}
                    >
                      <span>
                        <bdi>
                          {t("ui.homeWidgets.homeGoals.checksFraction", {
                            passed,
                            total,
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
                  ) : (
                    <span className={css.checkFigure}>
                      <bdi>
                        {t("ui.homeWidgets.homeGoals.checksPassedSummary", {
                          passed,
                          total,
                          checks: "",
                        }).trim()}
                      </bdi>
                    </span>
                  ))}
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
              const summary = word
                ? goal.reason
                  ? t("ui.homeWidgets.homeGoals.openSummary", {
                      state: word,
                      reason: goal.reason,
                    })
                  : word
                : goal.reason;
              onOpen(goal.name, summary, href);
            }}
          >
            {body}
          </Row>
        ) : (
          <div className={css.goalRow}>{body}</div>
        );
        return (
          <li key={goal.id ?? goal.key} data-goal-key={goal.key}>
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
            {detail && !phone && !goal.agent && goal.joinPrompt && onOpen && (
              <CopyGoalPrompt key={goal.joinPrompt} prompt={goal.joinPrompt} />
            )}
            {detail && !phone && pending && onOpen && (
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
  if (variant !== "check-progress" || featureFirst) return list;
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

export function nothingNewText(t: Translate) {
  return t("ui.homeWidgets.homeGoals.nothingNew");
}

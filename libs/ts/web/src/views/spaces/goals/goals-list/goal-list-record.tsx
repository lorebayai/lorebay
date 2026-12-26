"use client";

import { useLocale, useTranslations } from "#translator";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { CheckPipsTrack } from "@lorebay/ui/check-pips";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { FactList, FactMeter, type Fact } from "@lorebay/ui/fact-list";
import { Link } from "@lorebay/ui/link";
import { Agent, Face, type Tone } from "@lorebay/ui/space-list";
import { StatusLine } from "@lorebay/ui/status-line";
import { WaitingCard, type WaitingAction } from "@lorebay/ui/waiting-card";
import {
  Check,
  Circle,
  CircleHelp,
  Pause,
  TriangleAlert,
  X,
} from "lucide-react";
import { useState, type ReactNode } from "react";
import { useFormats } from "@lorebay/ui/format";
import { ChecksTab } from "../goal-page/checks-tab";
import {
  cadenceWords,
  gateWords,
  targetTermsWords,
} from "../new-goal/goal-setup-view";
import { money } from "../goal-page/goal-model";
import { UpdatesTab } from "../goal-page/updates-tab";
import { keepTogether } from "../../space-words";
import {
  checkTally,
  goalGates,
  type GoalListCheck,
  type GoalListGoal,
} from "./goals-list-model";
import { healthLabel, periodCode, shortName } from "./goal-words";
import css from "./goals-list-view.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;
const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

const marks = {
  "Off track": X,
  "At risk": TriangleAlert,
  "Update missing": CircleHelp,
  "On track": Check,
  Achieved: Check,
  "Blocked goal": Pause,
  Proposed: Circle,
  Dropped: Circle,
};
export function healthTone(health?: string): Tone {
  if (health === "Off track") return "off";
  if (health === "At risk") return "risk";
  if (health === "On track" || health === "Achieved") return "good";
  return "quiet";
}

function Pips({ checks }: { checks: readonly GoalListCheck[] }) {
  const marksIcon = (status: string) =>
    Object.hasOwn(marks, status) ? marks[status as keyof typeof marks] : Circle;
  const targetLines = goal.checks.filter(
    ({ target, targetTerms, hideTargetTerms }) =>
      !hideTargetTerms && (target || targetTerms),
  );
  return (
    <CheckPipsTrack
      states={checks.map(({ state }) => (state === "claimed" ? "says" : state))}
      variant="compact"
      aria-hidden="true"
    />
  );
}
export function ChecksFigure({
  checks,
  trackOnly,
}: {
  checks: readonly GoalListCheck[];
  trackOnly?: boolean;
}) {
  const t = useTranslations();
  const tally = checkTally(checks);
  const marksIcon = (status: string) =>
    Object.hasOwn(marks, status) ? marks[status as keyof typeof marks] : Circle;
  const targetLines = goal.checks.filter(
    ({ target, targetTerms, hideTargetTerms }) =>
      !hideTargetTerms && (target || targetTerms),
  );
  return (
    <span
      className={css.checkFigure}
      data-track-only={trackOnly || undefined}
      aria-hidden={trackOnly || undefined}
      aria-label={
        trackOnly ? undefined : t("web.goalPages.list.checksPassCount", tally)
      }
    >
      {!trackOnly && (
        <span className={css.checkCount}>
          <bdi>{t("web.goalPages.list.checksTally", tally)}</bdi>
        </span>
      )}
      <Pips checks={checks} />
    </span>
  );
}

function GoalFacts({ goal, phone }: { goal: GoalListGoal; phone: boolean }) {
  const t = useTranslations();
  const locale = useLocale();
  const { due, period, checks, budget, spend } = goal;
  const facts: Array<Fact & { id?: "spend" }> = [
    ...(due
      ? [{ label: t("web.goalPages.page.factDue"), value: keepTogether(due) }]
      : []),
    ...(period
      ? [
          {
            label: t("web.goalPages.record.factRepeats"),
            value: keepTogether(
              t("web.goalPages.record.everyPeriod", {
                code: periodCode(period),
                value: period,
              }),
            ),
          },
        ]
      : []),
    {
      label: t("web.goalPages.page.factChecks"),
      value: t("web.goalPages.list.checksTally", checkTally(checks)),
      figure: <Pips checks={checks} />,
    },
    ...(budget === undefined
      ? []
      : [
          {
            id: "spend" as const,
            label: t("web.goalPages.record.factSpend"),
            value:
              spend === undefined
                ? keepTogether(
                    t("web.goalPages.record.budgetSpendNone", {
                      budget: money(locale, budget),
                      code: periodCode(period),
                      value: period ?? "",
                    }),
                  )
                : t("web.goalPages.record.spendOfBudget", {
                    spend: money(locale, spend),
                    budget: money(locale, budget),
                    code: periodCode(period),
                    value: period ?? "",
                  }),
            figure:
              spend === undefined ? undefined : (
                <FactMeter share={budget ? spend / budget : 0} />
              ),
          },
        ]),
  ];
  if (!phone) return <FactList facts={facts} phone={false} />;
  const marksIcon = (status: string) =>
    Object.hasOwn(marks, status) ? marks[status as keyof typeof marks] : Circle;
  const targetLines = goal.checks.filter(
    ({ target, targetTerms, hideTargetTerms }) =>
      !hideTargetTerms && (target || targetTerms),
  );
  return (
    <dl className={css.phoneFacts}>
      {facts.map(({ id, label, value, figure }) => (
        <div
          key={id ?? label}
          data-full={(id === "spend" && spend === undefined) || undefined}
        >
          <dt>{label}</dt>
          <dd>
            {value}
            {figure}
          </dd>
        </div>
      ))}
    </dl>
  );
}

export interface GoalListRecordProps {
  goal: GoalListGoal;
  phone: boolean;
  reader: string;
  readerId: string;
  waiting?: WaitingAction;
  unavailable?: string;
  offline: boolean;
  requester?: ReactNode;
  openCheck?: string;
  openUpdates?: boolean;
  openWork?: boolean;
  onOpenCheck: (id: string | undefined) => void;
  onCheck: (id: string) => void;
}

export function GoalListRecord({
  goal,
  phone,
  readerId,
  waiting,
  unavailable,
  offline,
  requester,
  openCheck,
  openUpdates,
  openWork,
  onOpenCheck,
  onCheck,
}: GoalListRecordProps) {
  const t = useTranslations();
  const format = useFormats();
  const [more, setMore] = useState(false);
  const gates = goalGates(goal);
  const status = goal.finished ?? goal.health;
  const tone = healthTone(status);
  const request = goal.request;
  const noDecision = request && (unavailable || !waiting);
  const marksIcon = (status: string) =>
    Object.hasOwn(marks, status) ? marks[status as keyof typeof marks] : Circle;
  const targetLines = goal.checks.filter(
    ({ target, targetTerms, hideTargetTerms }) =>
      !hideTargetTerms && (target || targetTerms),
  );
  return (
    <article className={css.record}>
      <header>
        <div className={css.byline}>
          <span className={css.person}>
            <Face name={goal.owner} />
            <span dir="auto">{goal.owner}</span>
          </span>
          {goal.updated && (
            <span dir="auto">
              {keepTogether(
                t("web.goalPages.record.updated", { value: goal.updated }),
              )}
            </span>
          )}
          <span className={css.key}>{goal.key}</span>
        </div>
        {status ? (
          <StatusLine
            icon={marksIcon(status)}
            word={healthLabel(t, status)}
            tone={
              status === "Off track"
                ? "off"
                : tone === "risk"
                  ? "risk"
                  : tone === "good"
                    ? "on"
                    : "quiet"
            }
            reason={
              <>
                {keepTogether(goal.reason)}
                {goal.statedHealth && (
                  <>
                    {" "}
                    <span className={css.reasonDisclosure}>
                      ·{" "}
                      <Link
                        variant="ink"
                        render={<button type="button" />}
                        aria-expanded={more}
                        onClick={() => {
                          setMore(!more);
                        }}
                      >
                        {more
                          ? t("web.goalPages.record.fewerReasons")
                          : t("web.goalPages.record.oneMoreReason")}
                      </Link>
                    </span>
                  </>
                )}
              </>
            }
          />
        ) : (
          <p className={css.recordLine} dir="auto">
            {keepTogether(goal.reason)}
          </p>
        )}
        {more && (
          <p className={css.extraReason} dir="auto">
            {goal.statedHealth}
          </p>
        )}
      </header>
      {!phone && waiting && <WaitingCard action={waiting} />}
      {noDecision && (
        <WaitingCard
          action={{
            id: request.id,
            heading: t("web.goalPages.record.waitingOn", {
              you: request.deciderId === readerId ? "yes" : "no",
              name: isolate(shortName(request.decider)),
            }),
            lead: requester,
            title: request.question,
            short: request.question,
            detail: (
              <>
                <bdi>
                  {keepTogether(
                    t("web.goalPages.record.askedAgo", { age: request.age }),
                  )}
                </bdi>
                {unavailable &&
                  (offline ? (
                    <p>{unavailable}</p>
                  ) : (
                    <CapabilityLine cause="read-only">
                      {unavailable}
                    </CapabilityLine>
                  ))}
              </>
            ),
            openLabel: t("web.goalPages.waiting.review"),
            actions: undefined,
          }}
        />
      )}
      <section
        className={css.checks}
        aria-label={
          goal.finished
            ? t("web.goalPages.record.finalChecks")
            : t("web.goalPages.page.tabChecks")
        }
      >
        <h3 className={css.subheading}>
          {goal.finished
            ? t("web.goalPages.record.finalChecks")
            : t("web.goalPages.page.tabChecks")}{" "}
          <span>
            {format.number(
              goal.finished
                ? goal.checks.length
                : goal.checks.filter(({ state }) => state !== "passed").length,
            )}
          </span>
        </h3>
        <div className={css.checkList}>
          <ChecksTab
            appearance="record"
            checks={goal.checks.map((check) => ({
              ...check,
              canCheck:
                check.canCheck && goal.mayCheck && !goal.finished && !phone,
            }))}
            phone={phone}
            openCheck={openCheck}
            onOpenCheck={onOpenCheck}
            onCheck={onCheck}
            finalStep={
              !goal.finished && !goal.period && request?.kind !== "confirm"
                ? t.rich("web.goalPages.record.whenAllPass", {
                    you: goal.ownerId === readerId ? "yes" : "no",
                    name: shortName(goal.owner),
                    v: bdi,
                  })
                : undefined
            }
          />
        </div>
        {targetLines.length > 0 && (
          <div className={css.recordLine}>
            {targetLines.map(({ id, title, target, targetTerms }) => (
              <p key={id}>
                {keepTogether(
                  `${title} · ${targetTerms ?? (target ? targetTermsWords(t, format, target) : "")}`,
                )}
              </p>
            ))}
          </div>
        )}
      </section>
      <GoalFacts goal={goal} phone={phone} />
      {goal.agent && (
        <p className={css.by}>
          <Agent {...goal.agent} small label />
          {goal.agent.sponsor && (
            <span className={css.person}>
              {t.rich("web.goalPages.record.forSponsor", {
                name: goal.agent.sponsor,
                who: (chunks) => (
                  <>
                    <Face name={goal.agent?.sponsor ?? ""} />
                    <span>
                      <bdi>{chunks}</bdi>
                    </span>
                  </>
                ),
              })}
            </span>
          )}
        </p>
      )}
      {goal.updates && (
        <Disclosure defaultOpen={openUpdates}>
          <DisclosureTrigger>
            {t("web.goalPages.record.latestUpdate")}
          </DisclosureTrigger>
          <DisclosurePanel>
            <UpdatesTab {...goal.updates} />
          </DisclosurePanel>
        </Disclosure>
      )}
      {goal.workSummary && (
        <Disclosure defaultOpen={openWork}>
          <DisclosureTrigger>
            {t("web.goalPages.record.workAndResults")}
          </DisclosureTrigger>
          <DisclosurePanel className={css.requestFacts}>
            <p>{keepTogether(goal.workSummary)}</p>
            {(
              [
                [
                  "questions",
                  t("web.goalPages.record.waitingOnPeople"),
                  goal.workQuestions,
                ],
                ["results", t("web.goalPages.work.results"), goal.workResults],
              ] as const
            ).map(([key, title, items]) =>
              items?.length ? (
                <section key={key}>
                  <h4>
                    {title} <small>{format.number(items.length)}</small>
                  </h4>
                  <ul className={css.resultList}>
                    {items.map(({ id, title, about }) => (
                      <li key={id}>
                        <strong>{title}</strong>
                        <span>{keepTogether(about)}</span>
                      </li>
                    ))}
                  </ul>
                </section>
              ) : null,
            )}
          </DisclosurePanel>
        </Disclosure>
      )}
      {(goal.outcome ||
        goal.cadence ||
        goal.constraints ||
        gates.length > 0) && (
        <Disclosure>
          <DisclosureTrigger>
            {t("web.goalPages.record.terms")}
          </DisclosureTrigger>
          <DisclosurePanel className={css.requestFacts}>
            {goal.outcome && <p dir="auto">{goal.outcome}</p>}
            {goal.constraints && (
              <p>
                {keepTogether(
                  t("web.goalPages.record.constraints", {
                    value: goal.constraints,
                  }),
                )}
              </p>
            )}
            {goal.cadence && (
              <p>
                {keepTogether(
                  t("web.goalPages.record.updatesCadence", {
                    value: cadenceWords(t, goal.cadence),
                  }),
                )}
              </p>
            )}
            {gates.map((gate) => {
              const words = gateWords(t, gate);
              const marksIcon = (status: string) =>
    Object.hasOwn(marks, status) ? marks[status as keyof typeof marks] : Circle;
  const targetLines = goal.checks.filter(
    ({ target, targetTerms, hideTargetTerms }) =>
      !hideTargetTerms && (target || targetTerms),
  );
  return (
                <p key={words}>
                  {keepTogether(
                    t("web.goalPages.record.askBeforeGate", { value: words }),
                  )}
                </p>
              );
            })}
          </DisclosurePanel>
        </Disclosure>
      )}
    </article>
  );
}

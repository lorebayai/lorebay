import { AgentMark } from "@lorebay/ui/agent-mark";
import { formats } from "@lorebay/ui/format";
import { Link } from "@lorebay/ui/link";
import type { Translate } from "@lorebay/ui/messages";
import type { StatusLineProps } from "@lorebay/ui/status-line";
import {
  Check,
  Circle,
  CircleCheck,
  CircleDashed,
  CircleSlash,
  TriangleAlert,
  X,
} from "lucide-react";
import type { GoalText } from "../../api/decision-review";
import type { GoalRead, GoalReadCheck, GoalReadWaiting } from "../../api/goals";
import { routePath } from "../../routes";
import type { DetailsTabProps } from "../../views/spaces/goals/goal-page/details-tab";
import type {
  GoalCheck,
  GoalTab,
} from "../../views/spaces/goals/goal-page/goal-model";
import type { UpdatesTabProps } from "../../views/spaces/goals/goal-page/updates-tab";
import type { WorkTabProps } from "../../views/spaces/goals/goal-page/work-tab";
import { TermWords } from "../../views/spaces/requests/waiting-on-you/review-evidence";

const plain = (value: GoalText) =>
  value.parts.map((p) => ("quoted" in p ? p.quoted : p.inferred)).join(" ");
const isFull = (item: GoalRead["waiting"][number]): item is GoalReadWaiting =>
  "request" in item;

export const achievementRequestFor = (
  goal: GoalRead,
  reader: string | undefined,
) =>
  reader
    ? goal.waiting.find(
        (w): w is GoalReadWaiting =>
          isFull(w) && w.kind === "achievement" && w.waits_on.id === reader,
      )
    : undefined;

export const otherWaitingRequestFor = (
  goal: GoalRead,
  reader: string | undefined,
) =>
  reader
    ? goal.waiting.find(
        (w): w is GoalReadWaiting =>
          isFull(w) && w.kind !== "achievement" && w.waits_on.id === reader,
      )
    : undefined;

export const defaultGoalTab = (goal: GoalRead): GoalTab =>
  goal.state === "proposed" ? "details" : "checks";

export const goalIsReady = (goal: GoalRead) =>
  goal.state === "active" &&
  goal.kind === "finite" &&
  goal.checks.length > 0 &&
  goal.checks.every((c) => c.state === "passed" || c.state === "claimed_pass");

const healthMeta = {
  off_track: ["web.goalPages.words.healthOffTrack", "off", "danger", X],
  blocked_goal: [
    "web.goalPages.words.healthBlockedGoal",
    "risk",
    "warning",
    TriangleAlert,
  ],
  at_risk: [
    "web.goalPages.words.healthAtRisk",
    "risk",
    "warning",
    TriangleAlert,
  ],
  update_missing: [
    "web.goalPages.words.healthUpdateMissing",
    "risk",
    "warning",
    TriangleAlert,
  ],
  on_track: ["web.goalPages.words.healthOnTrack", "on", "positive", Check],
  proposed: [
    "web.goalPages.words.healthProposed",
    "neutral",
    "positive",
    CircleDashed,
  ],
} as const;

export function projectGoalStatus(
  t: Translate,
  goal: GoalRead,
  locale: string,
  timeZone: string,
  options?: { omitNoAgentLine?: boolean; onCheckAgain?: () => void },
): StatusLineProps {
  const fmt = formats(locale, timeZone);
  if (goal.state === "achieved") {
    return {
      word: t("web.goalPages.words.healthAchieved"),
      tone: "on",
      icon: CircleCheck,
      reason: goal.finished
        ? t("web.goalPages.page.achievedBy", {
            date: fmt.monthDay(goal.finished.at),
            name: goal.finished.by.name,
          })
        : undefined,
    };
  }
  if (goal.state === "dropped" || goal.state === "declined") {
    const dropped = goal.state === "dropped";
    const meta =
      dropped && goal.finished
        ? t("web.goalPages.page.droppedBy", {
            date: fmt.monthDay(goal.finished.at),
            name: goal.finished.by.name,
          })
        : goal.finished?.words;
    return {
      word: t(
        dropped
          ? "web.goalPages.words.healthDropped"
          : "web.goalPages.page.healthDeclined",
      ),
      tone: "quiet",
      icon: CircleSlash,
      reason:
        dropped && goal.finished?.reason
          ? `${meta ? `${meta} · ` : ""}${goal.finished.reason}`
          : meta,
    };
  }
  if (goal.state === "proposed") {
    const proposed =
      goal.proposed && "by" in goal.proposed ? goal.proposed : undefined;
    return {
      word: t("web.goalPages.words.healthProposed"),
      tone: "neutral",
      icon: CircleDashed,
      reason: proposed
        ? `${t("web.goalPages.page.proposedBy", {
            agent: proposed.by.agent.name,
            person: proposed.by.person.name,
          })} · ${fmt.monthDay(proposed.at)}`
        : undefined,
    };
  }
  const notYet =
    goal.confirmation && "not_yet" in goal.confirmation
      ? goal.confirmation.not_yet
      : undefined;
  if (notYet) {
    return {
      word: t("web.goalPages.waiting.notYet"),
      tone: "risk",
      icon: TriangleAlert,
      reason: (
        <>
          {notYet.words}
          {options?.onCheckAgain && (
            <>
              {" · "}
              <Link
                render={<button type="button" />}
                onClick={options.onCheckAgain}
              >
                {t("web.goalPages.page.checkAgain")}
              </Link>
            </>
          )}
        </>
      ),
    };
  }
  if (goalIsReady(goal)) {
    return {
      word: t("web.goalPages.page.healthReady"),
      tone: "on",
      icon: CircleCheck,
      reason: goal.health.reason || undefined,
    };
  }
  const [key, tone, , icon] = goal.health.health
    ? healthMeta[goal.health.health]
    : ([
        "web.goalPages.words.stateActive",
        "neutral",
        "positive",
        Circle,
      ] as const);
  const reason =
    goal.health.reason ||
    (goal.no_agent && !options?.omitNoAgentLine
      ? goal.no_agent.line
      : undefined);
  const fired = goal.health.fired;
  return {
    word: t(key),
    tone,
    icon,
    reason,
    additional:
      fired.length > 0 ? (
        <ul>
          {fired.map((f, i) => (
            <li key={i}>{f.reason}</li>
          ))}
        </ul>
      ) : undefined,
    additionalLabel:
      fired.length > 1
        ? t("web.goalPages.page.moreReasons", { count: fired.length })
        : undefined,
  };
}

function checkState(
  goalState: GoalRead["state"],
  check: GoalReadCheck,
): GoalCheck["state"] {
  if (goalState === "proposed") return "proposed";
  if (check.reset !== null && check.state !== "passed") return "cleared";
  if (check.state === "passed") return "passed";
  if (check.state === "failed") return "failed";
  return check.state === "claimed_pass" ? "claimed" : "unchecked";
}

function findingEvidenceLines(
  finding: GoalReadCheck["findings"][number],
): string[] {
  const ev = finding.evidence;
  return [ev?.link, ev?.note, ev?.file?.removed, ev?.file?.short_link].filter(
    (v): v is string => Boolean(v),
  );
}

export function projectGoalChecks(
  t: Translate,
  goal: GoalRead,
  locale: string,
  timeZone: string,
): GoalCheck[] {
  const fmt = formats(locale, timeZone);
  return goal.checks.map((check) => {
    const setter = check.findings.find(
      (f) => f.sets_state && f.wording_version === check.wording_version,
    );
    const others = check.findings.filter((f) => f !== setter);
    const ev = setter?.evidence;
    const file = ev?.file;
    const link = ev?.link ?? (file && !file.removed ? file.short_link : null);
    const label = file?.name ?? ev?.link ?? undefined;
    const extra = [ev?.note, file?.removed].filter((v): v is string =>
      Boolean(v),
    );
    const src = setter?.source;
    const by: GoalCheck["by"] = src
      ? src.vendor
        ? {
            kind: "agent",
            name: src.by.name,
            forName: src.sponsor?.name,
            harness: { harness: src.vendor, provenance: "declared" },
          }
        : { kind: "text", text: src.by.name }
      : undefined;
    const history = others.flatMap((f) => {
      const lines = findingEvidenceLines(f);
      return lines.length ? [`${f.words} (${lines.join(" · ")})`] : [f.words];
    });
    return {
      id: check.id,
      number: check.key,
      title: plain(check.wording),
      state: checkState(goal.state, check),
      finding: setter?.words ?? check.state_line,
      by,
      summary: check.state_line,
      observedOn: setter ? fmt.monthDay(setter.recorded_at) : undefined,
      wordingVersion: String(check.wording_version),
      proof: link && label ? { href: link, label } : undefined,
      proofWords: check.evidence_needed
        ? plain(check.evidence_needed)
        : undefined,
      proofNeeded: check.evidence_needed ? (
        <>
          {t("web.goalPages.page.proofNeededLabel")}:{" "}
          <TermWords value={check.evidence_needed} />
        </>
      ) : undefined,
      evidence: extra.length > 0 ? extra : undefined,
      history: history.length > 0 ? history : undefined,
      decider: check.decider?.in_place?.words ?? check.decider?.name,
    };
  });
}

export function projectGoalUpdates(
  t: Translate,
  goal: GoalRead,
): UpdatesTabProps {
  const current = goal.doing_now
    ? {
        title: goal.doing_now.headline,
        age: goal.doing_now.age,
        ageText: goal.doing_now.age,
      }
    : undefined;
  const u = goal.latest_update;
  if (!u) return { current, updates: [] };
  const [labelKey, , tone] = healthMeta[u.health];
  const body = [u.plan, u.remaining, u.next, u.stopped]
    .filter((part): part is string => Boolean(part))
    .join(" · ");
  return {
    byline: [
      {
        kind: "agent",
        name: u.agent.name,
        forName: u.sponsor.name,
        harness: { harness: u.agent.vendor, provenance: "declared" },
      },
    ],
    current,
    updates: [
      {
        date: u.at,
        title: u.headline,
        text: body || (u.done ? u.words : ""),
        health: { label: t(labelKey), tone },
      },
    ],
    next: u.next_update_due ?? undefined,
  };
}

export function projectGoalWork(
  t: Translate,
  goal: GoalRead,
  namespace: string,
  space: string,
  inboxBase?: string,
  namespaceId?: string,
): Omit<WorkTabProps, "mapHref"> {
  const c = goal.work.counts;
  const pairs: readonly [string, number][] = [
    [t("web.goalPages.page.workPlanned"), c.planned],
    [t("web.goalPages.page.workWorking"), c.working],
    [t("web.goalPages.page.workWaiting"), c.waiting],
    [t("web.goalPages.page.workDone"), c.done],
    [t("web.goalPages.page.workFailed"), c.failed],
    [t("web.goalPages.page.workCanceled"), c.canceled],
  ];
  const summary = pairs
    .filter(([, count]) => count > 0)
    .map(([label, count]) =>
      t("web.goalPages.page.workCountSummary", { label, count }),
    );
  const questions = goal.work.questions.map((q) => {
    if ("say" in q) return { title: q.say, line: "" };
    const href =
      inboxBase && namespaceId
        ? `${inboxBase}?namespace=${encodeURIComponent(namespaceId)}&request=${encodeURIComponent(q.id)}`
        : undefined;
    return { title: q.title, line: q.key, href };
  });
  return {
    lanes: [],
    summary: summary.length > 0 ? summary : undefined,
    questions: questions.length > 0 ? questions : undefined,
    results: goal.work.results.map((r) => ({
      title: r.title,
      line: r.review,
      href: routePath("task", { namespace, space, key: r.key }),
    })),
  };
}

export function projectGoalDetails(
  t: Translate,
  goal: GoalRead,
  locale: string,
): DetailsTabProps {
  const utc = formats(locale, "UTC");
  const isProposed = goal.state === "proposed";
  const proposed =
    goal.proposed && "by" in goal.proposed ? goal.proposed : undefined;
  const spendLines = [
    goal.spend.words,
    ...goal.spend.figures.map((f) => f.words),
    ...(goal.spend.coverage === false
      ? [t("web.goalPages.page.spendCoverageMissing")]
      : []),
  ].filter(Boolean);
  const terms: DetailsTabProps["terms"][number][] = [
    ...(isProposed
      ? [
          {
            label: t("web.goalPages.details.outcome"),
            value: <TermWords value={goal.terms.outcome} />,
          },
        ]
      : []),
    {
      id: "owner",
      label: t("web.goalPages.page.ownerLabel"),
      value: goal.owner.name,
    },
    { id: "key", label: t("web.goalPages.page.keyLabel"), value: goal.key },
    ...(isProposed && goal.checks.length > 0
      ? [
          {
            label: t("web.goalPages.page.checksLabel"),
            value: (
              <ul>
                {goal.checks.map((c) => (
                  <li key={c.id}>
                    <TermWords value={c.wording} />
                    {c.evidence_needed && (
                      <>
                        {" · "}
                        <TermWords value={c.evidence_needed} />
                      </>
                    )}
                  </li>
                ))}
              </ul>
            ),
          },
        ]
      : []),
    ...(goal.terms.budget
      ? [
          {
            label: t("web.goalPages.page.budgetLabel"),
            value: <TermWords value={goal.terms.budget.words} />,
          },
        ]
      : []),
    ...(goal.terms.deadline
      ? [
          {
            id: "due" as const,
            label: t("web.goalPages.page.dueLabel"),
            value: utc.monthDay(goal.terms.deadline),
          },
        ]
      : goal.terms.period
        ? [
            {
              id: "due" as const,
              label: t("web.goalPages.page.repeatsLabel"),
              value: t("web.goalPages.record.everyPeriod", {
                code: goal.terms.period,
                value: goal.terms.period,
              }),
            },
          ]
        : []),
    {
      id: "check_in",
      label: t("web.goalPages.page.cadenceLabel"),
      value: t("web.goalPages.timeline.cadence", {
        code: goal.terms.cadence,
        value: goal.terms.cadence,
      }),
    },
    ...(goal.terms.constraints
      ? [
          {
            label: t("web.goalPages.page.constraintsLabel"),
            value: <TermWords value={goal.terms.constraints} />,
          },
        ]
      : []),
    ...(goal.terms.gates.length > 0
      ? [
          {
            id: "ask_before" as const,
            label: t("web.goalPages.details.askBefore"),
            value:
              goal.terms.gates.length === 1 && goal.terms.gates[0] ? (
                <>
                  <TermWords value={goal.terms.gates[0].wording} />{" "}
                  {goal.terms.gates[0].person.name}
                </>
              ) : (
                <ul>
                  {goal.terms.gates.map((g) => (
                    <li key={g.id}>
                      <TermWords value={g.wording} /> {g.person.name}
                    </li>
                  ))}
                </ul>
              ),
          },
        ]
      : []),
    ...(proposed
      ? [
          {
            label: t("web.goalPages.page.proposedAtLabel"),
            value: `${proposed.by.agent.name} → ${proposed.by.person.name} · v${String(proposed.version)} · ${utc.monthDay(proposed.at)}`,
          },
        ]
      : [
          {
            label: t("web.goalPages.page.recordedAtLabel"),
            value: `${goal.terms.made.by.name} · ${goal.terms.made.channel} · v${String(goal.terms.version)} · ${utc.monthDay(goal.terms.made.at)}`,
          },
        ]),
    ...(!isProposed && spendLines.length > 0
      ? [
          {
            label: t("web.goalPages.page.spendLabel"),
            value: (
              <ul>
                {spendLines.map((line, i) => (
                  <li key={i}>{line}</li>
                ))}
              </ul>
            ),
          },
        ]
      : []),
  ];
  return {
    outcome: <TermWords value={goal.terms.outcome} />,
    recorded: isProposed,
    terms,
  };
}

export function projectGoalWorking(t: Translate, goal: GoalRead) {
  if (!goal.pursuer) return undefined;
  const mark = (
    <AgentMark
      name={goal.pursuer.agent.name}
      harness={goal.pursuer.agent.vendor}
      provenance="declared"
    />
  );
  if (!goal.doing_now) {
    return {
      label: t("web.goalPages.updates.now"),
      value: mark,
    };
  }
  return {
    label: t("web.goalPages.updates.now"),
    value: goal.doing_now.headline,
    detail: goal.doing_now.age,
    figure: mark,
  };
}

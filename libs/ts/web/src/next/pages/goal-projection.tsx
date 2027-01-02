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
import type { ReactNode } from "react";
import type { GoalText } from "../../api/decision-review";
import type {
  GoalHistory,
  GoalRead,
  GoalReadCheck,
  GoalReadWaiting,
} from "../../api/goals";
import { routePath } from "../../routes";
import { basedRouteHref } from "../../shell/route-navigation";
import type { DetailsTabProps } from "../../views/spaces/goals/goal-page/details-tab";
import type {
  GoalCheck,
  GoalTab,
} from "../../views/spaces/goals/goal-page/goal-model";
import type { UpdatesTabProps } from "../../views/spaces/goals/goal-page/updates-tab";
import type { WorkTabProps } from "../../views/spaces/goals/goal-page/work-tab";
import { TermWords } from "../../views/spaces/requests/waiting-on-you/review-evidence";

export const plain = (value: GoalText) =>
  value.parts.map((p) => ("quoted" in p ? p.quoted : p.inferred)).join(" ");
const isFull = (item: GoalRead["waiting"][number]): item is GoalReadWaiting =>
  "request" in item;
const hasEvidence = (f: GoalReadCheck["findings"][number]) =>
  Boolean(f.evidence?.link || f.evidence?.note || f.evidence?.file);
const isWarningHealth = (h: GoalRead["health"]["health"]) =>
  h === "off_track" ||
  h === "blocked_goal" ||
  h === "at_risk" ||
  h === "update_missing";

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

export { hasGoalBackedWait } from "../../api/goals";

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
  goal.checks.every((c) => c.state === "passed");

export const goalCanConfirm = (goal: GoalRead) =>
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

function additionalReasons(t: Translate, goal: GoalRead) {
  const fired = goal.health.fired;
  return {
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

function targetTermsText(
  t: Translate,
  target: NonNullable<GoalReadCheck["target"]>,
  checkWording?: string,
) {
  const direction = t(
    target.direction === "at_least"
      ? "web.goals.setup.directionAtLeast"
      : "web.goals.setup.directionAtMost",
  );
  const terms = t("web.goals.setup.targetTerms", {
    direction,
    target: target.target,
    baseline: target.baseline,
    unit: target.unit,
  });
  const metric = target.name.trim();
  const includeMetric =
    metric.length > 0 &&
    metric.toLowerCase() !== (checkWording ?? "").trim().toLowerCase();
  return includeMetric ? `${metric}: ${terms}` : terms;
}

export function projectGoalClaimText(goal: GoalRead): string | undefined {
  if (goal.confirmation && "label" in goal.confirmation) {
    return goal.confirmation.label;
  }
  return undefined;
}

export function projectGoalStatus(
  t: Translate,
  goal: GoalRead,
  locale: string,
  timeZone: string,
  options?: { onCheckAgain?: () => void },
): StatusLineProps & { word: string } {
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
    const when = proposed
      ? `${fmt.monthDay(proposed.at)} ${fmt.time(proposed.at)}`
      : undefined;
    return {
      word: t("web.goalPages.words.healthProposed"),
      tone: "neutral",
      icon: CircleDashed,
      reason: proposed
        ? `${t("web.goalPages.page.proposedBy", {
            agent: proposed.by.agent.name,
            person: proposed.by.person.name,
          })} · ${when ?? ""}`
        : undefined,
    };
  }
  const extra = additionalReasons(t, goal);
  const warning = isWarningHealth(goal.health.health)
    ? healthMeta[goal.health.health]
    : undefined;
  const notYet =
    goal.confirmation && "not_yet" in goal.confirmation
      ? goal.confirmation.not_yet
      : undefined;
  if (notYet) {
    const [wordKey, tone, , icon] = warning ?? [
      "web.goalPages.waiting.notYet",
      "risk",
      "warning",
      TriangleAlert,
    ];
    return {
      word: t(wordKey),
      tone,
      icon,
      ...extra,
      reason: (
        <>
          {warning && goal.health.reason ? `${goal.health.reason} · ` : null}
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
  if (goalIsReady(goal) && !warning) {
    return {
      word: t("web.goalPages.page.healthReady"),
      tone: "on",
      icon: CircleCheck,
      reason: goal.health.reason || undefined,
      ...extra,
    };
  }
  const [key, tone, , icon] =
    warning ??
    (goal.health.health
      ? healthMeta[goal.health.health]
      : ([
          "web.goalPages.words.stateActive",
          "neutral",
          "positive",
          Circle,
        ] as const));
  return {
    word: t(key),
    tone,
    icon,
    reason: goal.health.reason || undefined,
    ...extra,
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

type FindingEvidence = GoalReadCheck["findings"][number]["evidence"];

type CheckFileAddress = {
  namespace: string;
  space: string;
  webBase: string;
  key: string;
  check: string;
};

function findingFile(
  evidence: FindingEvidence | undefined,
  { webBase, ...address }: CheckFileAddress,
) {
  const file = evidence?.file;
  if (!file || file.removed) return undefined;
  const href = file.name
    ? basedRouteHref(webBase, "goal_check_file", {
        ...address,
        name: file.name,
      })
    : (file.short_link ??
      basedRouteHref(webBase, "file", { ...address, path: file.id }));
  return href ? { href, label: file.name, kind: "file" as const } : undefined;
}

function historyNode(
  f: GoalReadCheck["findings"][number],
  address: CheckFileAddress,
): ReactNode {
  const ev = f.evidence;
  const file = findingFile(ev, address);
  const parts: ReactNode[] = [f.words];
  if (ev?.link) {
    parts.push(
      " · ",
      <Link key="link" href={ev.link}>
        {ev.link}
      </Link>,
    );
  }
  if (file) {
    parts.push(
      " · ",
      <Link key="file" href={file.href}>
        {file.label}
      </Link>,
    );
  }
  if (ev?.note) parts.push(` · ${ev.note}`);
  if (ev?.file?.removed) parts.push(` · ${ev.file.removed}`);
  return <>{parts}</>;
}

export function projectGoalChecks(
  t: Translate,
  goal: GoalRead,
  locale: string,
  timeZone: string,
  access: {
    namespace: string;
    webBase: string;
    canCheck?: boolean;
    reader?: string;
  },
): GoalCheck[] {
  const fmt = formats(locale, timeZone);
  const space = {
    namespace: access.namespace,
    space: goal.space.slug,
    webBase: access.webBase,
  };
  return goal.checks.map((check) => {
    const address = { ...space, key: goal.key, check: check.key };
    const setter = check.findings.find((f) => f.id === check.state_finding);
    const others = check.findings.filter((f) => f !== setter);
    const ev = setter?.evidence;
    const file = findingFile(ev, address);
    const proof = ev?.link ? { href: ev.link, label: ev.link } : file;
    const proofLinks = ev?.link && file ? [file] : undefined;
    const extra = [ev?.note, ev?.file?.removed].filter((v): v is string =>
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
    const target = check.target
      ? {
          name: check.target.name,
          unit: check.target.unit,
          direction: check.target.direction,
          baseline: check.target.baseline,
          target: check.target.target,
          version: check.wording_version,
          lines: [targetTermsText(t, check.target, plain(check.wording))],
          readings: check.findings
            .filter(
              (f): f is typeof f & { reading: NonNullable<typeof f.reading> } =>
                f.reading !== null,
            )
            .reverse()
            .map((f) => ({
              at: f.recorded_at,
              value: f.reading.value,
              unit: f.reading.unit,
              source: f.source.by.name,
              independent: f.independent,
              evidenced: hasEvidence(f),
              setsState: f === setter,
              version: f.wording_version,
            })),
        }
      : undefined;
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
      proof,
      proofLinks,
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
      history:
        others.length > 0
          ? others.map((finding) => historyNode(finding, address))
          : undefined,
      target,
      decider: check.decider?.in_place?.by.name ?? check.decider?.name,
      canCheck: access.canCheck === true && goal.state === "active",
      mayDecide: Boolean(
        check.decider &&
        (check.decider.in_place?.by.id ?? check.decider.id) === access.reader,
      ),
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
  const derived = goal.health.health;
  const [statedKey] = healthMeta[u.health];
  const checkById = new Map(goal.checks.map((c) => [c.id, c.key]));
  const verified = u.verified.map((v) => {
    const key = checkById.get(v.check);
    return key ? `${key}: ${v.text}` : v.text;
  });
  const text = [
    ...(u.done ? [u.words] : []),
    u.plan,
    ...verified,
    u.remaining,
    u.next,
    u.stopped,
  ]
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
        text,
        health: derived
          ? { label: t(healthMeta[derived][0]), tone: healthMeta[derived][2] }
          : undefined,
        reportedHealth:
          !derived || u.health !== derived
            ? t("web.goalPages.page.reportedHealthPrefix", {
                health: t(statedKey),
              })
            : undefined,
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

const periodOutcomes = {
  held: "held",
  failed: "failed",
  update_missing: "update-missing",
} as const;

export function projectGoalStanding(
  t: Translate,
  goal: GoalRead,
  locale: string,
) {
  const { standing } = goal;
  const unit = standing?.period ?? goal.terms.period;
  if (goal.terms.deadline || !unit) return {};
  // The server sends the newest first; the page draws the oldest first.
  const periods = standing?.periods
    .map(({ number, due_at, zone, result }) => ({
      name: t("web.goalPages.page.periodName", { unit, number }),
      date: formats(locale, zone).isoDay(due_at),
      outcome: periodOutcomes[result],
    }))
    .reverse();
  const current = standing?.current;
  if (!current) {
    return {
      periodUnit: unit,
      periods,
      dateLabel: t("web.goalPages.page.everyPeriod", {
        code: unit,
        value: unit,
      }),
    };
  }
  const next = new Date(
    `${formats(locale, current.zone).isoDay(current.due_at)}T00:00:00Z`,
  );
  next.setUTCDate(next.getUTCDate() + 1);
  const date = formats(locale, "UTC").dateTime(
    next,
    unit === "day" || unit === "week"
      ? { weekday: "long" }
      : { month: "long", day: "numeric" },
  );
  return {
    periodUnit: unit,
    periods,
    dateLabel: t("web.goalPages.page.repeatsAgain", { code: unit, date }),
    repeatsOn: date,
  };
}

export function projectGoalSpendLines(t: Translate, goal: GoalRead): string[] {
  if (
    goal.spend.budget === null &&
    goal.spend.total === null &&
    goal.spend.figures.length === 0 &&
    goal.spend.other_units.length === 0 &&
    goal.spend.stopped.length === 0
  ) {
    return [];
  }
  const otherUnits =
    goal.spend.budget !== null
      ? goal.spend.other_units.map((u) => u.words)
      : [];
  const coverageLines =
    goal.spend.coverage === false
      ? goal.spend.stopped.length > 0
        ? goal.spend.stopped.map((s) => s.words)
        : [t("web.goalPages.page.spendCoverageMissing")]
      : [];
  return [
    goal.spend.words,
    ...otherUnits,
    ...goal.spend.figures.map((f) => `${f.by.name}: ${f.words}`),
    ...coverageLines,
    goal.standing?.burn_rate ?? "",
  ].filter(Boolean);
}

export function projectGoalHistory(
  history: GoalHistory | undefined,
  locale: string,
  timeZone: string,
): DetailsTabProps["history"] {
  if (!history) return undefined;
  const local = formats(locale, timeZone);
  const items = history.items.flatMap((chapter) =>
    [...chapter.events].reverse().map((event, index) => ({
      id: `${String(chapter.number)}:${event.kind}:${event.id}:${String(index)}`,
      title: event.words,
      detail: [event.by, `${local.monthDay(event.at)} ${local.time(event.at)}`]
        .filter(Boolean)
        .join(" · "),
    })),
  );
  return items.length > 0 ? items : undefined;
}

export function projectGoalDetails(
  t: Translate,
  goal: GoalRead,
  locale: string,
  timeZone: string,
  history?: GoalHistory,
): DetailsTabProps {
  const utc = formats(locale, "UTC");
  const local = formats(locale, timeZone);
  const isProposed = goal.state === "proposed";
  const proposed =
    goal.proposed && "by" in goal.proposed ? goal.proposed : undefined;
  const gatesRow =
    goal.terms.gates.length > 0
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
      : [];
  const dueRow = goal.terms.deadline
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
            value: t("web.goalPages.page.everyPeriod", {
              code: goal.terms.period,
              value: goal.terms.period,
            }),
          },
        ]
      : [];
  const cadenceRow = {
    id: "check_in" as const,
    label: t("web.goalPages.page.cadenceLabel"),
    value: t("web.goalPages.page.cadence", {
      code: goal.terms.cadence,
      value: goal.terms.cadence,
    }),
  };
  const checksRow =
    isProposed && goal.checks.length > 0
      ? [
          {
            label: t("web.goalPages.page.checksLabel"),
            value: (
              <ul>
                {goal.checks.map((c) => (
                  <li key={c.id}>
                    <TermWords value={c.wording} />
                    {c.target
                      ? ` · ${targetTermsText(t, c.target, plain(c.wording))}`
                      : ""}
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
      : [];
  const budgetRow = goal.terms.budget
    ? [
        {
          label: t("web.goalPages.page.budgetLabel"),
          value: <TermWords value={goal.terms.budget.words} />,
        },
      ]
    : [];
  const constraintsRow = goal.terms.constraints
    ? [
        {
          label: t("web.goalPages.page.constraintsLabel"),
          value: <TermWords value={goal.terms.constraints} />,
        },
      ]
    : [];
  const proposedMeta = proposed
    ? [
        {
          label: t("web.goalPages.page.proposedAtLabel"),
          value: [
            `${proposed.by.agent.name} → ${proposed.by.person.name}`,
            ...(proposed.version >= 2 ? [`v${String(proposed.version)}`] : []),
            `${local.monthDay(proposed.at)} ${local.time(proposed.at)}`,
            ...(proposed.not_started ? [proposed.not_started] : []),
          ].join(" · "),
        },
      ]
    : [];
  const recordedMeta = !proposed
    ? [
        {
          label: t("web.goalPages.page.recordedAtLabel"),
          value: [
            `${goal.terms.made.by.name} · ${goal.terms.made.channel}`,
            ...(goal.terms.version >= 2
              ? [`v${String(goal.terms.version)}`]
              : []),
            `${local.monthDay(goal.terms.made.at)} ${local.time(goal.terms.made.at)}`,
          ].join(" · "),
        },
      ]
    : [];
  const ownerRow = {
    id: "owner" as const,
    label: t("web.goalPages.page.ownerLabel"),
    value: goal.owner.name,
  };
  const terms: DetailsTabProps["terms"][number][] = isProposed
    ? [
        ownerRow,
        ...budgetRow,
        ...gatesRow,
        ...checksRow,
        ...dueRow,
        cadenceRow,
        {
          label: t("web.goalPages.details.outcome"),
          value: <TermWords value={goal.terms.outcome} />,
        },
        ...constraintsRow,
        ...proposedMeta,
      ]
    : [
        ownerRow,
        { id: "key", label: t("web.goalPages.page.keyLabel"), value: goal.key },
        ...budgetRow,
        ...dueRow,
        cadenceRow,
        ...constraintsRow,
        ...gatesRow,
        ...recordedMeta,
      ];
  return {
    outcome: <TermWords value={goal.terms.outcome} />,
    recorded: isProposed,
    terms,
    history: projectGoalHistory(history, locale, timeZone),
  };
}

export function projectGoalWorking(
  t: Translate,
  goal: GoalRead,
  liveHref?: string,
) {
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
      liveHref,
      value: mark,
    };
  }
  return {
    label: t("web.goalPages.updates.now"),
    liveHref,
    value: goal.doing_now.headline,
    detail: goal.doing_now.age,
    figure: mark,
  };
}

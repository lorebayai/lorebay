import { isolateText } from "../task-live-view/model";
import type { Translate } from "@lorebay/ui/messages";
import { useFormats } from "@lorebay/ui/format";
import { outlineWords } from "../outline-words";
import { useTranslations } from "#translator";
import type { Formats } from "@lorebay/ui/format";
import { CheckPip } from "@lorebay/ui/check-pips";
import { DotStrip, type DotStripCell } from "@lorebay/ui/dot-strip";
import { Share } from "@lorebay/ui/goal-live-road";
import {
  PeriodGrid,
  type PeriodGridCell,
  type PeriodGridCheckState,
  type PeriodGridColumn,
  type PeriodGridFold,
  type PeriodGridProps,
  type PeriodGridRow,
  type PeriodGridWeek,
} from "@lorebay/ui/period-grid";
import { Face } from "@lorebay/ui/space-list";
import type {
  StandingGrid,
  StandingGridPeriod,
  StandingGridReading,
} from "./view-model";
import local from "./layout.module.css";

type CurrentPeriod = NonNullable<StandingGrid["current"]>;
type RolledOverPeriod = Pick<
  CurrentPeriod,
  "id" | "number" | "headline" | "spend" | "checks"
> &
  Pick<StandingGridPeriod, "state">;

export type ProjectedStandingGrid = StandingGrid & {
  rolledOver?: RolledOverPeriod;
};

const states = {
  held: { appearance: "check" },
  failed: { appearance: "cross" },
  missing: { appearance: "missing" },
  open: { appearance: "open", current: true },
} as const;

const statusKeys = {
  held: "web.goalOutlines.period.held",
  failed: "web.goalOutlines.period.failed",
  missing: "web.goalOutlines.period.missing",
  open: "web.goalOutlines.period.open",
} as const;

const renderCheck: PeriodGridProps["renderCheck"] = (state, size) =>
  state === "missing" ? null : (
    <CheckPip state={state} size={size} aria-hidden="true" />
  );

function quiet(period: StandingGridPeriod, grid: StandingGrid) {
  return (
    period.state === "held" &&
    grid.checks.every(({ id }) => period.checks[id]?.state === "passed") &&
    Object.values(period.runs).every((run) => !run?.failed) &&
    grid.taskKinds.every(
      ({ id, periodic }) => !periodic || (period.runs[id]?.runs ?? 0) > 0,
    ) &&
    !period.spend?.over &&
    !period.decisions?.lines?.length
  );
}

function spendWords(
  t: Translate,
  formats: Formats,
  { amount, over }: NonNullable<StandingGridPeriod["spend"]>,
) {
  const money = formats.money(amount, { minimumFractionDigits: 0 });
  return over
    ? t("web.goalOutlines.period.spendOver", { amount: money })
    : money;
}

function decisionWords(
  t: Translate,
  formats: Formats,
  decided: number,
  deadEnds = 0,
): string[] {
  if (deadEnds)
    return [
      outlineWords.tallyDecisions(t, { count: decided }),
      t("web.goalOutlines.period.deadEnds", { count: deadEnds }),
    ];
  return decided ? [formats.number(decided)] : [];
}

function checkCell(
  t: Translate,
  formats: Formats,
  reading: StandingGridReading | undefined,
  periodState: PeriodGridWeek["state"],
): PeriodGridCell {
  const value = reading?.dueDay
    ? t("web.goalOutlines.period.checkDue", {
        date: formats.monthDay(reading.dueDay),
      })
    : reading?.checked
      ? t("web.goalOutlines.period.checkedOn", {
          actor: isolateText(reading.checked.actor),
          date: formats.monthDay(reading.checked.day),
        })
      : reading?.value;
  return {
    mark:
      reading?.state ?? (periodState === "missing" ? "missing" : "unchecked"),
    lines: value === undefined ? undefined : [value],
    alert: reading?.state === "failed",
  };
}

function runCell(
  t: Translate,
  formats: Formats,
  runs: number,
  failed: number,
  periodic: boolean,
  firstCell: boolean,
): PeriodGridCell | undefined {
  if (!runs && !periodic) return undefined;
  const words = failed
    ? t("web.goalOutlines.period.runFailures", { runs, failed })
    : firstCell || !runs
      ? t("web.goalOutlines.period.runs", { count: runs })
      : formats.number(runs);
  return { lines: [words], alert: !!failed || !runs };
}

function phoneWeeks(
  t: Translate,
  formats: Formats,
  { periods, current, rolledOver, taskKinds }: ProjectedStandingGrid,
): PeriodGridWeek[] {
  const checkStates = ({ checks }: Pick<CurrentPeriod, "checks">) =>
    Object.fromEntries<PeriodGridCheckState | undefined>(
      Object.entries(checks).map(([id, reading]) => [id, reading?.state]),
    );
  const weeks = periods.map<PeriodGridWeek>((period) => {
    const alerts = period.spend?.over
      ? [spendWords(t, formats, period.spend)]
      : [];
    for (const { id, label, periodic } of taskKinds) {
      const { failed = 0, runs = 0 } = period.runs[id] ?? {};
      if (failed)
        alerts.push(
          t("web.goalOutlines.period.kindFailures", {
            failed,
            runs,
            kind: label,
          }),
        );
      if (periodic && !runs)
        alerts.push(t("web.goalOutlines.period.noRun", { kind: label }));
    }
    return {
      id: period.id,
      label: t("web.goalOutlines.period.week", { number: period.number }),
      month: "",
      day: "",
      state: period.state,
      checks: checkStates(period),
      note: alerts.length ? formats.list(alerts, "comma") : undefined,
    };
  });
  if (rolledOver) {
    weeks.push({
      id: rolledOver.id,
      label: t("web.goalOutlines.period.week", { number: rolledOver.number }),
      month: "",
      day: "",
      state: rolledOver.state,
      checks: checkStates(rolledOver),
    });
  }
  if (current) {
    weeks.push({
      id: current.id,
      label: t("web.goalOutlines.period.week", { number: current.number }),
      month: "",
      day: "",
      state: "open",
      checks: checkStates(current),
      subtitle: t("web.goalOutlines.period.since", {
        date: formats.monthDay(current.since),
      }),
    });
  }
  return weeks;
}

function standingPeriodTable(
  t: Translate,
  formats: Formats,
  grid: ProjectedStandingGrid,
): NonNullable<Exclude<PeriodGridProps, { variant: "table" }>["table"]> {
  const { current, periods, rolledOver } = grid;
  const unit = t("web.goalOutlines.period.shortUnit", { unit: grid.unit });
  const columns = periods.map<PeriodGridColumn>((period) => ({
    id: period.id,
    label: t("web.goalOutlines.period.unitNumber", {
      unit,
      number: period.number,
    }),
    quiet: quiet(period, grid),
  }));
  if (rolledOver) {
    columns.push({
      id: rolledOver.id,
      label: t("web.goalOutlines.period.unitNumber", {
        unit,
        number: rolledOver.number,
      }),
    });
  }
  if (current) {
    columns.push({
      id: current.id,
      label: t("web.goalOutlines.period.numberNow", { number: current.number }),
      note: t("web.goalOutlines.period.since", {
        date: formats.monthDay(current.since),
      }),
      current: true,
    });
  }

  function cellsFor(
    closed: (
      period: StandingGridPeriod,
      index: number,
    ) => PeriodGridCell | undefined,
    open: (period: CurrentPeriod) => PeriodGridCell,
    rolledOverCell?: PeriodGridCell,
  ): PeriodGridRow["cells"] {
    return Object.fromEntries<PeriodGridCell | undefined>([
      ...periods.map(
        (period, index) => [period.id, closed(period, index)] as const,
      ),
      ...(rolledOver ? [[rolledOver.id, rolledOverCell] as const] : []),
      ...(current ? [[current.id, open(current)] as const] : []),
    ]);
  }

  const spine = {
    id: "spine",
    label: t("web.goalOutlines.period.spine"),
    eyebrow: true,
    cells: cellsFor(
      ({ state, spend }) => ({
        lines: spend
          ? [t(statusKeys[state]), spendWords(t, formats, spend)]
          : [t(statusKeys[state])],
      }),
      ({ headline, spend }) => ({
        lines: [
          ...(headline
            ? [outlineWords.titleQuoted(t, { title: isolateText(headline) })]
            : []),
          ...(spend === undefined
            ? []
            : [
                t("web.goalOutlines.period.spendSoFar", {
                  amount: formats.money(spend, { minimumFractionDigits: 0 }),
                }),
              ]),
        ],
      }),
      rolledOver && {
        lines: [t(statusKeys[rolledOver.state])],
        content: (
          <div className={local.frozen}>
            {rolledOver.headline && (
              <div>
                {t.rich("web.goalOutlines.period.headline", {
                  headline: () => <bdi>{rolledOver.headline}</bdi>,
                })}
              </div>
            )}
            {rolledOver.spend !== undefined && (
              <div>
                {t("web.goalOutlines.period.spendSoFar", {
                  amount: formats.money(rolledOver.spend, {
                    minimumFractionDigits: 0,
                  }),
                })}
              </div>
            )}
          </div>
        ),
      },
    ),
  };

  const checks = grid.checks.map<PeriodGridRow>(({ id, label }) => {
    const frozen =
      rolledOver &&
      checkCell(t, formats, rolledOver.checks[id], rolledOver.state);
    return {
      id: `check:${id}`,
      label,
      cells: cellsFor(
        (period) => checkCell(t, formats, period.checks[id], period.state),
        (period) => checkCell(t, formats, period.checks[id], "open"),
        frozen && {
          ...frozen,
          lines: undefined,
          content: <span className={local.frozen}>{frozen.lines?.[0]}</span>,
        },
      ),
    };
  });

  const tasks = grid.taskKinds.map<PeriodGridRow>(
    ({ id, label, periodic }, row) => ({
      id: `kind:${id}`,
      label,
      cells: cellsFor(
        (period, column) => {
          const { runs = 0, failed = 0 } = period.runs[id] ?? {};
          return runCell(
            t,
            formats,
            runs,
            failed,
            periodic,
            row === 0 && column === 0,
          );
        },
        ({ work }) => ({
          content: work
            .filter(({ kind }) => kind === id)
            .map(({ key, title, done, working, planned }) => (
              <div key={key}>
                <span className={local.work}>
                  <span className={local.workShare}>
                    <Share
                      done={done}
                      live={working}
                      planned={planned}
                      label={t("web.goalOutlines.period.work", {
                        done,
                        working,
                        planned,
                      })}
                    />
                  </span>{" "}
                  {key}
                  {title ? ` ${title}` : ""}
                </span>
              </div>
            )),
        }),
      ),
    }),
  );

  const decided = {
    id: "decided",
    label: outlineWords.laneAsked(t),
    eyebrow: true,
    cells: cellsFor(
      ({ decisions }) => ({
        lines: decisions
          ? [
              ...decisionWords(
                t,
                formats,
                decisions.decided,
                decisions.deadEnds,
              ),
              ...(decisions.lines ?? []),
            ]
          : [],
      }),
      ({ requests, decisions }) => ({
        content: (
          <>
            {requests.map(({ id, asker, text, age }) => (
              <div key={id}>
                <span>
                  {id} <Face name={asker} size="sm" /> {text} · {age}
                </span>
              </div>
            ))}
            {decisions.map(({ text, deadEnd }, index) => (
              <div key={index}>
                {text}
                {deadEnd && <div>⊣ {deadEnd}</div>}
              </div>
            ))}
          </>
        ),
      }),
    ),
  };

  const periodsById = new Map(periods.map((period) => [period.id, period]));
  function fold(columns: readonly PeriodGridColumn[]): PeriodGridFold {
    const run = columns.map(({ id }) => {
      const period = periodsById.get(id);
      if (!period) throw new Error("Only closed periods can be folded.");
      return period;
    });
    const first = run[0];
    const last = run.at(-1);
    if (!first || !last) throw new Error("A fold summarizes adjacent periods.");

    const spend = run.flatMap(({ spend }) => (spend ? [spend.amount] : []));
    const lines = [
      t("web.goalOutlines.period.heldFold", { count: run.length }),
    ];
    if (spend.length) {
      const min = Math.min(...spend);
      const max = Math.max(...spend);
      lines.push(
        t("web.goalOutlines.period.spendFold", {
          range:
            min === max
              ? formats.money(min, { minimumFractionDigits: 0 })
              : t("web.goalOutlines.period.spendRange", {
                  min: formats.money(min, { minimumFractionDigits: 0 }),
                  max,
                }),
          unit,
        }),
      );
    }
    const decisions = run.reduce(
      (sum, period) => sum + (period.decisions?.decided ?? 0),
      0,
    );
    const deadEnds = run.reduce(
      (sum, period) => sum + (period.decisions?.deadEnds ?? 0),
      0,
    );

    return {
      label: t("web.goalOutlines.period.numberRange", {
        unit,
        first: first.number,
        last: last.number,
      }),
      description: t("web.goalOutlines.period.allHeld", { count: run.length }),
      cells: Object.fromEntries<PeriodGridCell | undefined>([
        [spine.id, { lines }],
        ...checks.map(
          ({ id }) =>
            [
              id,
              {
                mark: "passed",
                lines: [
                  t("web.goalOutlines.period.foldMultiplier", {
                    count: run.length,
                  }),
                ],
              },
            ] as const,
        ),
        ...grid.taskKinds.map(({ id, periodic }, row) => {
          const runs = run.reduce(
            (sum, period) => sum + (period.runs[id]?.runs ?? 0),
            0,
          );
          return [
            `kind:${id}`,
            runCell(
              t,
              formats,
              runs,
              0,
              periodic,
              row === 0 && first === periods[0],
            ),
          ] as const;
        }),
        [decided.id, { lines: decisionWords(t, formats, decisions, deadEnds) }],
      ]),
    };
  }

  return {
    name: t("web.goalOutlines.period.byRow"),
    columns,
    groups: [[spine], checks, tasks, [decided]],
    fold,
  };
}

export function StandingPeriodGrid({
  grid,
  agent,
  phone,
}: {
  grid: ProjectedStandingGrid;
  agent: string;
  phone: boolean;
}) {
  const formats = useFormats();
  const t = useTranslations();
  const table = standingPeriodTable(t, formats, grid);
  const summary = grid.current &&
    grid.summary && {
      number: grid.current.number,
      age: formats.ago(grid.summary.ageMinutes),
      due: formats.monthDay(grid.summary.due),
    };
  const closedPeriods = grid.rolledOver
    ? [...grid.periods, grid.rolledOver]
    : grid.periods;
  const cells = closedPeriods.map<DotStripCell>(({ id, number, state }) => ({
    id,
    label: t("web.goalOutlines.period.unitNumber", {
      unit: t("web.goalOutlines.period.shortUnit", { unit: grid.unit }),
      number,
    }),
    ...states[state],
    status: t(statusKeys[state]),
  }));
  if (grid.current) {
    cells.push({
      id: grid.current.id,
      label: t("web.goalOutlines.period.unitNumber", {
        unit: t("web.goalOutlines.period.shortUnit", { unit: grid.unit }),
        number: grid.current.number,
      }),
      ...states.open,
      status: t(statusKeys.open),
    });
  }
  return (
    <>
      <DotStrip
        name={t("web.goalOutlines.period.name")}
        word={t("web.goalOutlines.period.name")}
        continuation={
          summary
            ? t("web.goalOutlines.period.continuation", summary)
            : undefined
        }
        words={
          summary
            ? t("web.goalOutlines.period.summary", summary)
            : t("web.goalOutlines.period.name")
        }
        variant={phone ? "words" : "auto"}
        cells={cells}
      />
      {phone ? (
        <PeriodGrid
          variant="phone"
          name={t("web.goalOutlines.period.name")}
          agent={agent}
          checks={grid.checks}
          weeks={phoneWeeks(t, formats, grid)}
          table={table}
          labels={{ week: (label) => label }}
          renderCheck={renderCheck}
        />
      ) : (
        <PeriodGrid variant="table" {...table} renderCheck={renderCheck} />
      )}
    </>
  );
}

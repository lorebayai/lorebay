import { CheckPip } from "@lorebay/ui/check-pips";
import { DotStrip, type DotStripCell } from "@lorebay/ui/dot-strip";
import { count, Share } from "@lorebay/ui/goal-live-road";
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
  held: { status: "held", appearance: "check" },
  failed: { status: "failed", appearance: "cross" },
  missing: { status: "update missing", appearance: "missing" },
  open: { status: "open", appearance: "open", current: true },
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

function spendWords({
  amount,
  over,
}: NonNullable<StandingGridPeriod["spend"]>) {
  return `$${String(amount)}${over ? " over" : ""}`;
}

function decisionWords(decided: number, deadEnds = 0): string[] {
  if (deadEnds)
    return [count(decided, "decision"), count(deadEnds, "dead end")];
  return decided ? [String(decided)] : [];
}

function checkCell(
  reading: StandingGridReading | undefined,
  periodState: PeriodGridWeek["state"],
): PeriodGridCell {
  return {
    mark:
      reading?.state ?? (periodState === "missing" ? "missing" : "unchecked"),
    lines: reading?.value === undefined ? undefined : [reading.value],
    alert: reading?.state === "failed",
  };
}

function runCell(
  runs: number,
  failed: number,
  periodic: boolean,
  firstCell: boolean,
): PeriodGridCell | undefined {
  if (!runs && !periodic) return undefined;
  const words = failed
    ? `${String(runs)} · ${String(failed)} failed`
    : firstCell || !runs
      ? count(runs, "run")
      : String(runs);
  return { lines: [words], alert: !!failed || !runs };
}

function phoneWeeks({
  periods,
  current,
  rolledOver,
  taskKinds,
}: ProjectedStandingGrid): PeriodGridWeek[] {
  const checkStates = ({ checks }: Pick<CurrentPeriod, "checks">) =>
    Object.fromEntries<PeriodGridCheckState | undefined>(
      Object.entries(checks).map(([id, reading]) => [id, reading?.state]),
    );
  const weeks = periods.map<PeriodGridWeek>((period) => {
    const alerts = period.spend?.over ? [spendWords(period.spend)] : [];
    for (const { id, label, periodic } of taskKinds) {
      const { failed = 0, runs = 0 } = period.runs[id] ?? {};
      if (failed)
        alerts.push(
          `${String(failed)} of ${String(runs)} ${label} runs failed`,
        );
      if (periodic && !runs) alerts.push(`No ${label} run`);
    }
    return {
      id: period.id,
      label: `Week ${String(period.number)}`,
      month: "",
      day: "",
      state: period.state,
      checks: checkStates(period),
      note: alerts.join(" · ") || undefined,
    };
  });
  if (rolledOver) {
    weeks.push({
      id: rolledOver.id,
      label: `Week ${String(rolledOver.number)}`,
      month: "",
      day: "",
      state: rolledOver.state,
      checks: checkStates(rolledOver),
    });
  }
  if (current) {
    weeks.push({
      id: current.id,
      label: `Week ${String(current.number)}`,
      month: "",
      day: "",
      state: "open",
      checks: checkStates(current),
      subtitle: current.since,
    });
  }
  return weeks;
}

function standingPeriodTable(
  grid: ProjectedStandingGrid,
): NonNullable<Exclude<PeriodGridProps, { variant: "table" }>["table"]> {
  const { unit, current, periods, rolledOver } = grid;
  const columns = periods.map<PeriodGridColumn>((period) => ({
    id: period.id,
    label: `${unit} ${String(period.number)}`,
    quiet: quiet(period, grid),
  }));
  if (rolledOver) {
    columns.push({
      id: rolledOver.id,
      label: `${unit} ${String(rolledOver.number)}`,
    });
  }
  if (current) {
    columns.push({
      id: current.id,
      label: `${String(current.number)} now`,
      note: current.since,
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
    label: "Spine",
    eyebrow: true,
    cells: cellsFor(
      ({ state, spend }) => ({
        lines: spend
          ? [states[state].status, spendWords(spend)]
          : [states[state].status],
      }),
      ({ headline, spend }) => ({
        lines: [
          ...(headline ? [`“${headline}”`] : []),
          ...(spend === undefined ? [] : [`$${String(spend)} so far`]),
        ],
      }),
      rolledOver && {
        lines: [states[rolledOver.state].status],
        content: (
          <div className={local.frozen}>
            {rolledOver.headline && (
              <div>
                “<bdi>{rolledOver.headline}</bdi>”
              </div>
            )}
            {rolledOver.spend !== undefined && (
              <div>${String(rolledOver.spend)} so far</div>
            )}
          </div>
        ),
      },
    ),
  };

  const checks = grid.checks.map<PeriodGridRow>(({ id, label }) => ({
    id: `check:${id}`,
    label,
    cells: cellsFor(
      (period) => checkCell(period.checks[id], period.state),
      (period) => checkCell(period.checks[id], "open"),
      rolledOver && {
        ...checkCell(rolledOver.checks[id], rolledOver.state),
        lines: undefined,
        content: (
          <span className={local.frozen}>{rolledOver.checks[id]?.value}</span>
        ),
      },
    ),
  }));

  const tasks = grid.taskKinds.map<PeriodGridRow>(
    ({ id, label, periodic }, row) => ({
      id: `kind:${id}`,
      label,
      cells: cellsFor(
        (period, column) => {
          const { runs = 0, failed = 0 } = period.runs[id] ?? {};
          return runCell(runs, failed, periodic, row === 0 && column === 0);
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
                      label={`${String(done)} done, ${String(working)} working, ${String(planned)} planned`}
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
    label: "Asked and decided",
    eyebrow: true,
    cells: cellsFor(
      ({ decisions }) => ({
        lines: decisions
          ? [
              ...decisionWords(decisions.decided, decisions.deadEnds),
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
    const lines = [`held ×${String(run.length)}`];
    if (spend.length) {
      const min = Math.min(...spend);
      const max = Math.max(...spend);
      const range = min === max ? String(min) : `${String(min)}–${String(max)}`;
      lines.push(`$${range}/${unit}`);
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
      label: `${unit} ${String(first.number)}–${String(last.number)}`,
      description: `${count(run.length, "period")}, all held`,
      cells: Object.fromEntries<PeriodGridCell | undefined>([
        [spine.id, { lines }],
        ...checks.map(
          ({ id }) =>
            [
              id,
              { mark: "passed", lines: [`×${String(run.length)}`] },
            ] as const,
        ),
        ...grid.taskKinds.map(({ id, periodic }, row) => {
          const runs = run.reduce(
            (sum, period) => sum + (period.runs[id]?.runs ?? 0),
            0,
          );
          return [
            `kind:${id}`,
            runCell(runs, 0, periodic, row === 0 && first === periods[0]),
          ] as const;
        }),
        [decided.id, { lines: decisionWords(decisions, deadEnds) }],
      ]),
    };
  }

  return {
    name: "Periods by row",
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
  const table = standingPeriodTable(grid);
  const closedPeriods = grid.rolledOver
    ? [...grid.periods, grid.rolledOver]
    : grid.periods;
  const cells = closedPeriods.map<DotStripCell>(({ id, number, state }) => ({
    id,
    label: `${grid.unit} ${String(number)}`,
    ...states[state],
  }));
  if (grid.current) {
    cells.push({
      id: grid.current.id,
      label: `${grid.unit} ${String(grid.current.number)}`,
      ...states.open,
    });
  }
  return (
    <>
      <DotStrip
        name="Periods"
        word="Periods"
        continuation={grid.now || undefined}
        words={grid.now ? `Periods · ${grid.now}` : "Periods"}
        variant={phone ? "words" : "auto"}
        cells={cells}
      />
      {phone ? (
        <PeriodGrid
          variant="phone"
          name="Periods"
          agent={agent}
          checks={grid.checks}
          weeks={phoneWeeks(grid)}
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

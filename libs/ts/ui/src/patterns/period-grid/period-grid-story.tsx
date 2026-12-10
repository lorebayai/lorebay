import { Repeat } from "lucide-react";
import { FigureTray } from "../figure/figure-tray-story";
import {
  PeriodGrid,
  type PeriodGridCell,
  type PeriodGridCheckState,
  type PeriodGridColumn,
  type PeriodGridProps,
  type PeriodGridRow,
  type PeriodGridWeek,
} from "./period-grid";
import styles from "./period-grid-stories.module.css";

type WeekGridProps = Exclude<PeriodGridProps, { variant: "table" }>;
type TableGridProps = Extract<PeriodGridProps, { variant: "table" }>;

const checks = [
  { id: "ledger", label: "Ledger reconciled" },
  { id: "invoices", label: "Invoices filed" },
  { id: "variance", label: "Variance under 2%" },
];

const passed = {
  scout: "passed",
  invoices: "passed",
  variance: "passed",
} as const;

function week(
  date: string,
  label: string,
  state: PeriodGridWeek["state"] = "held",
  results: PeriodGridWeek["checks"] = passed,
  note?: string,
): PeriodGridWeek {
  const [month = "", day = ""] = label.split(" ");
  return {
    id: `2026-${date}`,
    label,
    month,
    day,
    state,
    checks: results,
    note,
    subtitle: state === "open" ? "This week · ends tomorrow" : undefined,
  };
}

export const weeklyClose: WeekGridProps = {
  name: "Weekly close, by week",
  agent: "Scout",
  checks,
  weeks: [
    week("09-21", "Sep 21"),
    week("09-28", "Sep 28"),
    week("10-05", "Oct 5"),
    week("10-12", "Oct 12"),
    week("10-19", "Oct 19"),
    week("10-26", "Oct 26"),
    week(
      "11-02",
      "Nov 2",
      "failed",
      { ...passed, variance: "failed" },
      "Variance 2.6%",
    ),
    week("11-09", "Nov 9"),
    week("11-16", "Nov 16", "open", {
      scout: "passed",
      invoices: "says",
      variance: "unchecked",
    }),
  ],
  takeaway: "Held 7 of 8 weeks.",
  continuation: "This week, 1 of 3 checks pass so far.",
};

export const missingUpdate: WeekGridProps = {
  ...weeklyClose,
  name: "Weekly close, Jul 13 to Sep 7",
  weeks: [
    week(
      "07-13",
      "Jul 13",
      "failed",
      { ...passed, invoices: "failed" },
      "Invoices filed late",
    ),
    week("07-20", "Jul 20"),
    week("07-27", "Jul 27"),
    week("08-03", "Aug 3"),
    week("08-10", "Aug 10", "missing", {}, "No update from Scout"),
    week("08-17", "Aug 17"),
    week("08-24", "Aug 24"),
    week("08-31", "Aug 31"),
    week("09-07", "Sep 7"),
  ],
  takeaway: "Held 7 of 9 weeks.",
  continuation: "Failed the week of Jul 13; no update came the week of Aug 10.",
};

export const longCheck: WeekGridProps = {
  ...weeklyClose,
  limit: 6,
  checks: checks.map((check) =>
    check.id === "scout"
      ? {
          ...check,
          label:
            "Ledger reconciled against every bank feed, including the two EMEA accounts",
        }
      : check,
  ),
};

const tableDates = [
  "Aug 31",
  "Sep 7",
  "Sep 14",
  "Sep 21",
  "Sep 28",
  "Oct 5",
  "Oct 12",
  "Oct 19",
  "Oct 26",
  "Nov 2",
  "Nov 9",
  "Nov 16",
  "Nov 23",
  "Nov 30",
];

const tableColumns: PeriodGridColumn[] = tableDates.map((label, index) => ({
  id: String(index + 1),
  label,
}));

const runRows = [
  {
    id: "daily",
    label: "Daily reconcile",
    counts: [6, 6, 7, 7, 7, 6, 7, 0, 7, 3, 6, 7, 6, 3],
  },
  {
    id: "weekly",
    label: "Weekly report",
    counts: [1, 1, 1, 1, 1, 1, 1, 0, 1, 0, 1, 1, 1, 0],
  },
  {
    id: "extra",
    label: "Extra",
    counts: [0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1, 0, 0],
  },
];

const statuses: Readonly<Record<string, string>> = {
  "6": "Failed",
  "8": "Incomplete",
  "10": "Open",
};

const tableGroups: TableGridProps["groups"] = [
  [
    {
      id: "status",
      label: "Status",
      eyebrow: true,
      cells: Object.fromEntries<PeriodGridCell>(
        tableColumns.map(({ id }) => [id, { lines: [statuses[id] ?? "Held"] }]),
      ),
    },
  ],
  checks.map(({ id, label }) => ({
    id,
    label,
    cells: Object.fromEntries<PeriodGridCell>(
      tableColumns.map((column) => {
        let mark: PeriodGridCheckState = "passed";
        if (column.id === "6" && id === "variance") mark = "failed";
        if (column.id === "8") mark = "unchecked";
        return [column.id, { mark }];
      }),
    ),
  })),
  runRows.map(({ id, label, counts }) => ({
    id,
    label,
    cells: Object.fromEntries<PeriodGridCell>(
      counts.map((count, index) => {
        const columnId = String(index + 1);
        if (id === "daily" && columnId === "6") {
          return [columnId, { lines: ["5 · 1 failed"], alert: true }];
        }
        if (id === "daily" && columnId === "8") {
          return [columnId, { lines: ["0 runs"], alert: true }];
        }
        return [columnId, { lines: [String(count)] }];
      }),
    ),
  })),
  [
    {
      id: "notes",
      label: "Notes",
      eyebrow: true,
      cells: {
        "6": { lines: ["Variance 2.6%"] },
        "8": { lines: ["Bank feed unavailable"] },
        "10": { content: "Final review tomorrow." },
      },
    },
  ],
];

export const weeklyCloseTable: TableGridProps = {
  name: "Weekly close, period table",
  variant: "table",
  columns: tableColumns.slice(0, 10).map((column, index) => ({
    ...column,
    quiet: index < 5,
    current: index === 9,
  })),
  groups: tableGroups,
  fold: (columns) => {
    const count = String(columns.length);
    return {
      label: `×${count}`,
      description: `${count} periods, all held`,
      cells: {
        status: { lines: [`held ×${count}`] },
        ...Object.fromEntries<PeriodGridCell>(
          checks.map(({ id }) => [
            id,
            { mark: "passed", lines: [`×${count}`] },
          ]),
        ),
        ...Object.fromEntries<PeriodGridCell>(
          runRows.map(({ id, counts }) => {
            const sum = columns.reduce(
              (total, column) => total + (counts[Number(column.id) - 1] ?? 0),
              0,
            );
            return [id, { lines: [String(sum)] }];
          }),
        ),
      },
    };
  },
};

const longLabels: Readonly<Record<string, string>> = {
  status: "Weekly close status for all bank entries",
  ledger: "Ledger reconciled against all bank feeds",
  invoices: "Invoices filed with supporting documents",
  variance: "Variance under 2% across all departments",
  daily: "Daily reconcile of all open bank entries",
  weekly: "Weekly report for the whole finance team",
  extra: "Extra runs to review month-end variances",
  notes: "Notes on exceptions and outstanding work",
};

const worstCaseCells: Readonly<Record<string, PeriodGridRow["cells"]>> = {
  status: { "10": { lines: ["Held"] }, "14": { lines: ["Open"] } },
  notes: {
    "1": {
      lines: [
        "Ledger balanced",
        "Bank feed restored",
        "Invoices filed",
        "Variances reviewed",
        "Report distributed",
      ],
    },
    "10": { lines: ["Close reviewed"] },
    "14": {
      content: "Final review of the remaining entries is planned for Friday.",
    },
  },
};

export const weeklyCloseTableWorstCase: TableGridProps = {
  ...weeklyCloseTable,
  columns: tableColumns.map((column, index) => ({
    ...column,
    current: index === tableColumns.length - 1,
  })),
  groups: tableGroups.map((rows) =>
    rows.map((row) => ({
      ...row,
      label: longLabels[row.id] ?? row.label,
      cells: { ...row.cells, ...worstCaseCells[row.id] },
    })),
  ),
};

export function PeriodGridExample({
  props,
  title = "Weekly close · Ops & support",
}: {
  props: PeriodGridProps;
  title?: string;
}) {
  return (
    <div
      className={styles.stage}
      data-size={props.variant === "phone" ? "phone" : undefined}
    >
      <FigureTray title={title} icon={Repeat}>
        <PeriodGrid {...props} />
      </FigureTray>
    </div>
  );
}

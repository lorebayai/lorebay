import { Repeat } from "lucide-react";
import { FigureTray } from "../figure/figure-tray-story";
import {
  PeriodGrid,
  type PeriodGridProps,
  type PeriodGridWeek,
} from "./period-grid";
import styles from "./period-grid-stories.module.css";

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

export const weeklyClose: PeriodGridProps = {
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

export const missingUpdate: PeriodGridProps = {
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

export const longCheck: PeriodGridProps = {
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

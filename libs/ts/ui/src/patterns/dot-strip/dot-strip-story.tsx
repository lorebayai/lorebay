import { useTranslations } from "#translator";
import { Repeat, Target } from "lucide-react";
import { Figure } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import {
  DotStrip,
  dotStripTable,
  type DotStripCell,
  type DotStripProps,
} from "./dot-strip";
import styles from "./dot-strip-stories.module.css";

const standingStates = {
  held: { status: "Held", appearance: "check" },
  failed: { status: "Failed", appearance: "cross" },
  missing: { status: "Update missing", appearance: "missing" },
  open: { status: "Open", appearance: "open", current: true },
} as const;

type StandingState = keyof typeof standingStates;

function standingCell(
  id: string,
  date: string,
  state: StandingState = "held",
  note?: string,
): DotStripCell {
  return { id, label: `Week of ${date}`, note, ...standingStates[state] };
}

export const weekly = [
  standingCell("2026-09-21", "Sep 21"),
  standingCell("2026-09-28", "Sep 28"),
  standingCell("2026-10-05", "Oct 5"),
  standingCell("2026-10-12", "Oct 12"),
  standingCell("2026-10-19", "Oct 19"),
  standingCell("2026-10-26", "Oct 26"),
  standingCell("2026-11-02", "Nov 2", "failed", "Variance 2.6%"),
  standingCell("2026-11-09", "Nov 9"),
  standingCell("2026-11-16", "Nov 16", "open"),
];

export const halfYear = [
  standingCell("2026-05-25", "May 25"),
  standingCell("2026-06-01", "Jun 1"),
  standingCell("2026-06-08", "Jun 8"),
  standingCell("2026-06-15", "Jun 15"),
  standingCell("2026-06-22", "Jun 22"),
  standingCell("2026-06-29", "Jun 29"),
  standingCell("2026-07-06", "Jul 6"),
  standingCell("2026-07-13", "Jul 13", "failed", "Invoices filed late"),
  standingCell("2026-07-20", "Jul 20"),
  standingCell("2026-07-27", "Jul 27"),
  standingCell("2026-08-03", "Aug 3"),
  standingCell("2026-08-10", "Aug 10", "missing", "No update from Scout"),
  standingCell("2026-08-17", "Aug 17"),
  standingCell("2026-08-24", "Aug 24"),
  standingCell("2026-08-31", "Aug 31"),
  standingCell("2026-09-07", "Sep 7"),
  standingCell("2026-09-14", "Sep 14"),
  ...weekly,
];

const longWord =
  "Reconcile every vendor invoice from the October and November batches before the year closes: held 7 of 8 weeks";

const healthStates = {
  on: { label: "On track", appearance: "positive" },
  risk: { label: "At risk", appearance: "caution" },
  off: { label: "Off track", appearance: "negative" },
  none: { label: "Not set yet", appearance: "empty" },
} as const;

type Health = keyof typeof healthStates;
const history: readonly Health[] = [
  "none",
  "none",
  "on",
  "on",
  "on",
  "risk",
  "risk",
];

export function healthStory(state: Health = "off"): DotStripProps {
  const cells = weekly.slice(1).map(({ id, label }, index) => {
    const record = history[index];
    const { label: status, appearance } = healthStates[record ?? state];
    return { id, label, status, appearance, current: record == null };
  });
  return {
    name: "Crew launch's health",
    cells,
    word: "Off track this week",
    continuation: "on track 3 of 6 weeks",
    words: (
      <>
        <strong>Off track this week</strong>, at risk the 2 weeks before, on
        track the 3 before that
      </>
    ),
    ends: ["7 weeks ago", "This week"],
    legend: (["on", "risk", "off"] as const).map((id) => ({
      id,
      ...healthStates[id],
    })),
  };
}

export function standingStory(
  cells: readonly DotStripCell[],
  example: "weekly" | "half-year" | "long" = "weekly",
): DotStripProps {
  const half = example === "half-year";
  const word = half
    ? "Held 22 of 25 weeks"
    : example === "long"
      ? longWord
      : "Held 7 of 8 weeks";
  const exceptions = half
    ? [
        "failed the weeks of Jul 13 and Nov 2",
        "update missing the week of Aug 10",
      ]
    : ["failed the week of Nov 2"];
  return {
    name: "Weekly close",
    cells,
    word,
    ends: [half ? "25 weeks ago" : "8 weeks ago", "This week"],
    words: (
      <span className={styles.clauses}>
        <span>
          <strong>{word}</strong>
        </span>
        {exceptions.map((exception) => (
          <span key={exception}>{exception}</span>
        ))}
      </span>
    ),
  };
}

export function DotStripExample({
  props,
  title = "Weekly close · Ops & support",
  health = false,
  phone = false,
}: {
  props: DotStripProps;
  title?: string;
  health?: boolean;
  phone?: boolean;
}) {
  const t = useTranslations();
  const table = dotStripTable(t, props.cells);
  const name = health
    ? `${props.name}, 8 weeks`
    : `${props.name}, the last ${String(props.cells.length - 1)} weeks`;
  return (
    <div className={styles.stage} data-size={phone ? "phone" : undefined}>
      <FigureTray title={title} icon={health ? Target : Repeat}>
        <Figure name={name} table={table}>
          <DotStrip {...props} />
        </Figure>
      </FigureTray>
    </div>
  );
}

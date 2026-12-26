import { useTranslations } from "#translator";
import { BarSeries, barSeriesTable } from "../../../patterns/bar-series";
import { Figure } from "../../../patterns/figure";

const minutesPerDay = 24 * 60;

export function RequestAges({
  ages,
  oldest,
}: {
  /** Minutes each open request has waited. */
  ages: readonly number[];
  /** The longest wait, as its row prints it. */
  oldest: string;
}) {
  const t = useTranslations();
  if (!ages.length) return null;
  const counts = new Map<number, number>();
  for (const minutes of ages) {
    // A clock running behind the server's can make a new request's age negative.
    const days = Math.max(0, Math.min(14, Math.floor(minutes / minutesPerDay)));
    counts.set(days, (counts.get(days) ?? 0) + 1);
  }
  const points = Array.from({ length: 15 }, (_, index) => {
    const days = 14 - index;
    return {
      id: String(days),
      label:
        days === 14
          ? t("ui.spaceOverview.requestAges.days14OrMore")
          : days === 0
            ? t("ui.spaceOverview.requestAges.under1Day")
            : t("ui.spaceOverview.requestAges.daysCount", { count: days }),
      value: counts.get(days) ?? 0,
    };
  });
  const name = t("ui.spaceOverview.requestAges.openRequestsByAge");
  return (
    <Figure
      name={name}
      takeaway={t("ui.spaceOverview.requestAges.oldestWaited", { oldest })}
      table={barSeriesTable(t, points, {
        caption: name,
        periodColumn: t("ui.spaceOverview.requestAges.daysWaiting"),
        valueColumn: t("ui.spaceOverview.requestAges.openRequests"),
        latestLabel: "",
        unit: "count",
      })}
    >
      <BarSeries
        name={name}
        points={points}
        latestLabel=""
        unit="count"
        values="peak"
        ticks="ends"
      />
    </Figure>
  );
}

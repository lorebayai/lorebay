import { useLocale, useTranslations } from "#translator";
import { Calendar } from "lucide-react";
import { Figure } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import {
  TimelineChart,
  TimelineChartDraft,
  type TimelineChartProps,
} from "./timeline-chart";
import { timelineChartTable } from "./timeline-chart-data";
import styles from "./timeline-chart-stories.module.css";

export function TimelineChartExample({
  chart,
  title = "Timeline",
  takeaway = "A request is due today, by 5:00 PM.",
  continuation = "Then Q4 customer stories, in 6 d.",
  size = "wide",
}: {
  chart: TimelineChartProps;
  title?: string;
  takeaway?: string;
  continuation?: string;
  size?: "wide" | "medium" | "small" | "agenda" | "phone";
}) {
  const t = useTranslations();
  const locale = useLocale();
  return (
    <div className={styles.stage} data-size={size}>
      <FigureTray title={title} icon={Calendar}>
        <Figure
          name="Deadlines, the next 4 weeks"
          takeaway={takeaway}
          continuation={continuation}
          table={timelineChartTable(t, chart.items, {
            today: chart.today,
            locale,
            caption: chart.name,
          })}
          state={
            chart.items.length
              ? undefined
              : {
                  kind: "empty",
                  message: "No deadlines in 4 weeks.",
                  illustration: <TimelineChartDraft />,
                }
          }
        >
          <TimelineChart {...chart} />
        </Figure>
      </FigureTray>
    </div>
  );
}

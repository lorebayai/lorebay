import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import {
  ageHistogramParts,
  countWaitAges,
  type AgeHistogramCounts,
} from "../../../patterns/age-histogram";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { partClassName } from "../../../styles/part-class-name";
import css from "./age-line.module.css";

export type AgeLineProps = Omit<PartProps<"div">, "children"> & {
  /** Elapsed wait in hours for each open change. */
  hours?: readonly number[];
  /** Pre-bucketed waits from the server, with the oldest wait in minutes. */
  waits?: { oldestMinutes: number; counts: AgeHistogramCounts };
  phone?: boolean;
};

export function AgeLine({
  hours = [],
  waits: serverWaits,
  phone = false,
  className,
  render,
  ...props
}: AgeLineProps) {
  const t = useTranslations();
  const formats = useFormats();
  let oldest: string;
  let counts: AgeHistogramCounts;
  if (serverWaits) {
    const total = Object.values(serverWaits.counts).reduce(
      (sum, value) => sum + value,
      0,
    );
    if (total <= 0) return null;
    oldest = formats.age(Math.max(0, serverWaits.oldestMinutes));
    counts = serverWaits.counts;
  } else {
    const waits = hours.filter((wait) => Number.isFinite(wait) && wait >= 0);
    if (!waits.length) return null;
    const age = waits.reduce((max, wait) => Math.max(max, wait), 0);
    oldest = formats.age(age < 1 ? Math.round(age * 60) : age * 60);
    counts = countWaitAges(waits.map((wait) => wait * 60));
  }
  const nonEmpty = Object.entries(counts).filter(([, count]) => count > 0);
  const [oldestWords, ...bucketWords] = ageHistogramParts(t, counts, oldest);
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(css.line, className),
        role: "group",
        "aria-label": formats.list(
          [
            t("ui.knowledge.ageLine.label"),
            ...(oldestWords ? [oldestWords] : []),
            ...bucketWords,
          ],
          "comma",
        ),
        children: (
          <>
            {phone && (
              <div className={css.bar} aria-hidden="true">
                {nonEmpty.map(([id, count]) => (
                  <span key={id} style={{ flexGrow: count }} />
                ))}
              </div>
            )}
            <div className={css.words} aria-hidden="true">
              <span>{oldestWords}</span>
              {bucketWords.map((words) => (
                <span key={words}>· {words}</span>
              ))}
            </div>
          </>
        ),
      },
      props,
    ),
    render,
  );
}

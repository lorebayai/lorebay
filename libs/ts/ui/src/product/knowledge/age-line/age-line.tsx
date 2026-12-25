import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import {
  ageHistogramWords,
  countWaitAges,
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
  hours: readonly number[];
  phone?: boolean;
};

export function AgeLine({
  hours,
  phone = false,
  className,
  render,
  ...props
}: AgeLineProps) {
  const t = useTranslations();
  const formats = useFormats();
  const waits = hours.filter((hours) => Number.isFinite(hours) && hours >= 0);
  if (!waits.length) return null;
  const age = waits.reduce((oldest, wait) => Math.max(oldest, wait), 0);
  const oldest = formats.age(age < 1 ? Math.round(age * 60) : age * 60);
  const counts = countWaitAges(waits.map((wait) => wait * 60));
  const nonEmpty = Object.entries(counts).filter(([, count]) => count > 0);
  const [oldestWords, ...bucketWords] = ageHistogramWords(
    t,
    counts,
    oldest,
  ).split(" · ");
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

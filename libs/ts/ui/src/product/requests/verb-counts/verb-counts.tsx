import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { useFormats } from "../../../format";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./verb-counts.module.css";

const verbs = ["answer", "approve", "review", "decide"] as const;

export type RequestVerb = (typeof verbs)[number];

const verbKeys = {
  answer: "ui.requests.verbCounts.answer",
  approve: "ui.requests.verbCounts.approve",
  review: "ui.requests.verbCounts.review",
  decide: "ui.requests.verbCounts.decide",
} as const satisfies Record<RequestVerb, string>;

export type VerbCount = {
  verb: RequestVerb;
  count: number;
  label?: string;
};

export type VerbCountsProps = Omit<PartProps<"span">, "children"> & {
  counts: readonly VerbCount[];
  loading?: boolean;
  phone?: boolean;
};

function CountItems({ counts }: { counts: readonly VerbCount[] }) {
  const t = useTranslations();
  const formats = useFormats();
  return counts.map(({ verb, count, label }) => (
    <span className={styles.verbCount} data-zero={count === 0} key={verb}>
      <span className={styles.verbTicks} aria-hidden="true">
        {Array.from({ length: Math.min(6, count) }, (_, position) => (
          <span className={styles.tick} key={position} data-verb={verb} />
        ))}
      </span>
      <span>
        <b className={styles.number}>
          {count > 99 ? "99+" : formats.number(count)}
        </b>{" "}
        {label ?? t(verbKeys[verb])}
      </span>
    </span>
  ));
}

export function VerbCounts({
  counts,
  loading,
  phone,
  className,
  render,
  ...props
}: VerbCountsProps) {
  const visible = counts.filter(({ count }) => count > 0);
  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.verbCounts, className),
        "aria-hidden": loading || undefined,
        "data-loading": loading || undefined,
        "data-phone": phone || undefined,
        "data-four-verbs": visible.length === 4 || undefined,
        children: <CountItems counts={visible} />,
      },
      props,
    ),
    render,
  );
}

export type RequestVerbCountsProps = Omit<PartProps<"div">, "children"> & {
  /** Nonnegative whole counts. Values above 99 display as 99+. */
  counts: Readonly<Record<RequestVerb, number>>;
  variant?: "inline" | "grid";
  /** Text after each count, such as "to answer". */
  verbLabel?: (verb: RequestVerb) => string;
};

export function RequestVerbCounts({
  counts,
  variant = "inline",
  verbLabel,
  className,
  render,
  ...props
}: RequestVerbCountsProps) {
  const t = useTranslations();
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.requestChipCounts, className),
        "data-variant": variant,
        children: (
          <CountItems
            counts={verbs.map((verb) => ({
              verb,
              count: counts[verb],
              label: verbLabel ? verbLabel(verb) : t(verbKeys[verb]),
            }))}
          />
        ),
      },
      props,
    ),
    render,
  );
}

import { mergeProps, renderElement } from "@ui-sdk/react/primitive";
import type { PartProps } from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { InlineOverflow } from "../../styles/inline-overflow";
import { partClassName } from "../../styles/part-class-name";
import styles from "./consequence-list.module.css";

export type ConsequenceRow = {
  id: string;
  label: ReactNode;
  content: ReactNode;
};

export type ConsequenceCount = {
  id: string;
  content: ReactNode;
};

type CountsHeading =
  { summary: ReactNode; label?: never } | { summary?: never; label: ReactNode };

export type ConsequenceListProps = Omit<PartProps<"div">, "children"> &
  (
    | { variant?: "grouped"; rows: readonly ConsequenceRow[] }
    | ({
        variant: "counts";
        rows?: readonly ConsequenceRow[];
        items: readonly ConsequenceCount[];
      } & CountsHeading)
  );

function ConsequenceRows({ rows }: { rows: readonly ConsequenceRow[] }) {
  return (
    <dl className={styles.rows}>
      {rows.map(({ id, label, content }) => (
        <div className={styles.row} key={id}>
          <dt>{label}</dt>
          <InlineOverflow as="dd">{content}</InlineOverflow>
        </div>
      ))}
    </dl>
  );
}

export function ConsequenceList(props: ConsequenceListProps) {
  if (props.variant === "counts") {
    const { className, render, variant, rows, items, summary, label, ...root } =
      props;
    return renderElement(
      "div",
      mergeProps(
        {
          className: partClassName(styles.list, className),
          "data-variant": variant,
          children: (
            <>
              {label === undefined ? (
                <p className={styles.summary}>{summary}</p>
              ) : (
                <p className={styles.caption}>{label}</p>
              )}
              <ul className={styles.counts} role="list">
                {items.map(({ id, content }) => (
                  <li key={id}>{content}</li>
                ))}
              </ul>
              {rows?.length ? <ConsequenceRows rows={rows} /> : null}
            </>
          ),
        },
        root,
      ),
      render,
    );
  }

  const { className, render, variant = "grouped", rows, ...root } = props;
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.list, className),
        "data-variant": variant,
        children: <ConsequenceRows rows={rows} />,
      },
      root,
    ),
    render,
  );
}

"use client";

import { useFormats } from "../../../format";
import {
  Empty,
  Person,
  Rows,
  dueWords,
  sizeLimit,
  type OpenRecord,
  type WidgetContentProps,
  type WidgetRequest,
} from "../widget-content";
import css from "./asked-by-you.module.css";

export type HomeAskedByYouRecord = {
  id: string;
  title: string;
  recipient: string;
  kind: WidgetRequest["kind"];
  age: string;
  ageMinutes: number;
  detail?: string;
  href?: string;
};

type Props = Pick<
  WidgetContentProps,
  "size" | "phone" | "preview" | "fullList" | "contributors"
> & {
  records: readonly HomeAskedByYouRecord[];
  onOpen: OpenRecord;
};

const requestKinds = Object.keys(dueWords) as WidgetRequest["kind"][];

export function HomeAskedByYou({
  records,
  size,
  phone,
  preview,
  fullList,
  contributors,
  onOpen,
}: Props) {
  const format = useFormats();
  if (!records.length)
    return (
      <Empty
        name="Asked by you"
        message="Requests you and your agents send will appear here while they wait for an answer."
      />
    );

  const recipients = [
    ...new Set(records.map(({ recipient }) => recipient)),
  ].sort((a, b) => a.localeCompare(b));
  const oldestFirst = [...records].sort((a, b) => b.ageMinutes - a.ageMinutes);
  const rows = (items: readonly HomeAskedByYouRecord[]) =>
    items.map(({ id, title, recipient, kind, age, detail, href }) => ({
      id,
      title,
      note: <Person name={recipient} contributors={contributors} />,
      mark: `${kind} · ${age}`,
      open: () => {
        onOpen(title, detail, href);
      },
    }));

  if (fullList) {
    return (
      <div className={css.groupedRows}>
        {recipients.map((recipient) => (
          <section key={recipient} aria-label={recipient}>
            <h3>
              <Person name={recipient} contributors={contributors} />
            </h3>
            <Rows
              rows={rows(
                oldestFirst.filter((record) => record.recipient === recipient),
              )}
            />
          </section>
        ))}
      </div>
    );
  }

  const kinds = requestKinds
    .map((kind) => ({
      kind,
      count: records.filter((record) => record.kind === kind).length,
    }))
    .filter(({ count }) => count > 0);
  const oldest = format
    .age(Math.max(...records.map(({ ageMinutes }) => ageMinutes)))
    .replace(" ", "\u00a0");

  return (
    <>
      {!phone && (
        <figure className={css.breakdown}>
          <div className={css.stack} aria-hidden="true">
            {kinds.map(({ kind, count }) => (
              <span key={kind} data-kind={kind} style={{ flexGrow: count }} />
            ))}
          </div>
          <figcaption>
            {kinds
              .map(
                ({ kind, count }) =>
                  `${String(count)} ${kind.toLowerCase()}${count === 1 ? "" : "s"}`,
              )
              .join(" · ")}
          </figcaption>
        </figure>
      )}
      <p className={css.caption}>
        <strong>{records.length} waiting</strong> · oldest {oldest}
      </p>
      {!phone &&
        (size === "S" && !preview ? (
          <div className={css.people}>
            {recipients.map((name) => (
              <Person name={name} contributors={contributors} key={name} />
            ))}
          </div>
        ) : (
          <Rows
            rows={rows(oldestFirst.slice(0, preview ? 1 : sizeLimit[size]))}
            preview={preview}
          />
        ))}
    </>
  );
}

import { useFormats } from "@lorebay/ui/format";
import { coverColors } from "@lorebay/ui/cover";
import type { ReactNode } from "react";
import { filled } from "../../../../slots";
import { mostRead, type Entry, type Folder } from "./model";
import styles from "./knowledge-view.module.css";

export function ReadMost({
  entries,
  hue,
  onEntry,
}: {
  entries: readonly Entry[];
  hue: Folder["hue"];
  onEntry: (id: string) => void;
}) {
  const format = useFormats();
  const top = mostRead(entries, format.compare);
  const max = top[0]?.count;
  if (!max) return null;
  return (
    <section
      className={[styles.most, coverColors(hue)].join(" ")}
      aria-label="Agents read most, last 14 days"
    >
      <h3>Agents read most, last 14 days</h3>
      <ul>
        {top.map(({ entry, count }) => (
          <li key={entry.id}>
            <button
              type="button"
              onClick={() => {
                onEntry(entry.id);
              }}
            >
              <span>{entry.name}</span>
              <i
                aria-hidden="true"
                style={{ inlineSize: `${String((count / max) * 100)}%` }}
              />
              <small>{count}</small>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function RulesLimit({
  count,
  percent,
  attempt,
  setBy,
  phone,
  end,
}: {
  count: number;
  percent?: number;
  attempt?: { required: number; remaining: number };
  setBy: string;
  phone?: boolean;
  end?: ReactNode;
}) {
  return (
    <div className={styles.limit} data-phone={phone || undefined}>
      <p>
        {count} {count === 1 ? "Rule" : "Rules"}
        {percent !== undefined && ` · ${String(percent)}% of the Rules limit`} ·
        set by {setBy}
        {filled(end) && " "}
        {end}
      </p>
      <p>
        Agents read these first. Lorebay can’t force an agent to follow them.
      </p>
      {attempt ? (
        <p>
          This change needs {String(attempt.required)}% of the Rules limit.{" "}
          {String(attempt.remaining)}% is left.
        </p>
      ) : percent !== undefined && percent >= 100 ? (
        <p>At the limit, you can’t add more Rules.</p>
      ) : percent !== undefined && percent >= 80 ? (
        <p>You’re near the Rules limit.</p>
      ) : null}
    </div>
  );
}

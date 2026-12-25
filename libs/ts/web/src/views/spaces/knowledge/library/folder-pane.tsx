import { useTranslations } from "#translator";
import { coverColors } from "@lorebay/ui/cover";
import { useFormats } from "@lorebay/ui/format";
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
  const t = useTranslations();
  const format = useFormats();
  const top = mostRead(entries, format.compare);
  const max = top[0]?.count;
  if (!max) return null;
  const heading = t("web.library.folderPane.readMost");
  return (
    <section
      className={[styles.most, coverColors(hue)].join(" ")}
      aria-label={heading}
    >
      <h3>{heading}</h3>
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
              <small>{format.number(count)}</small>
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
  const t = useTranslations();
  const format = useFormats();
  return (
    <div className={styles.limit} data-phone={phone || undefined}>
      <p>
        {t.rich("web.library.folderPane.rulesLimitSummary", {
          count,
          hasPercent: percent !== undefined ? "yes" : "no",
          percent: percent !== undefined ? format.number(percent) : "",
          setBy,
          person: (chunks) => <bdi>{chunks}</bdi>,
        })}
        {filled(end) && " "}
        {end}
      </p>
      <p>{t("web.library.folderPane.rulesLimitNote", { brand: t("brand") })}</p>
      {attempt ? (
        <p>
          {t("web.library.folderPane.rulesLimitAttempt", {
            required: format.number(attempt.required),
            remaining: format.number(attempt.remaining),
          })}
        </p>
      ) : percent !== undefined && percent >= 100 ? (
        <p>{t("web.library.folderPane.rulesLimitAt")}</p>
      ) : percent !== undefined && percent >= 80 ? (
        <p>{t("web.library.folderPane.rulesLimitNear")}</p>
      ) : null}
    </div>
  );
}

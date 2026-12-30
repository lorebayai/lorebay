import { useTranslations } from "#translator";
import { coverColors } from "@lorebay/ui/cover";
import { DailyReadsChart } from "@lorebay/ui/cover-numbers";
import { useFormats } from "@lorebay/ui/format";
import type { ReactNode } from "react";
import { filled } from "../../../../slots";
import {
  compareNames,
  entriesIn,
  folderNumbers,
  mostRead,
  syntheticRulesFolderId,
  type Folder,
} from "./model";
import styles from "./knowledge-view.module.css";

export function ReadFigures({
  folder,
  home,
  asOf,
  onEntry,
}: {
  folder: Folder;
  home: boolean;
  asOf?: string;
  onEntry: (id: string) => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const entries = entriesIn(folder);
  const top = mostRead(entries, format.compare);
  const max = top[0]?.count;
  if (!max) return null;
  const heading = t("web.library.folderPane.readMost");
  const children = home
    ? folder.folders.toSorted(
        (a, b) =>
          Number(b.id === syntheticRulesFolderId) -
            Number(a.id === syntheticRulesFolderId) ||
          compareNames(a, b, format.compare),
      )
    : [];
  // Rules sorts first and repeats other folders' entries, whose own color must win.
  const hueByEntry = new Map(
    children.flatMap((child) =>
      entriesIn(child).map(({ id }) => [id, child.hue] as const),
    ),
  );
  const hues = [...new Set([folder.hue, ...children.map(({ hue }) => hue)])];
  const days = hues.map((hue) => ({
    hue,
    counts: folderNumbers({
      ...folder,
      folders: [],
      entries: entries.filter(
        ({ id }) => (hueByEntry.get(id) ?? folder.hue) === hue,
      ),
    }).daily,
  }));
  const dates = Date.parse(asOf ?? "");
  const start = Number.isFinite(dates)
    ? format.monthDay(dates - 13 * 86_400_000)
    : undefined;
  return (
    <div className={styles.figures}>
      <section className={styles.most} aria-label={heading}>
        <h3>
          {heading} <small>{t("web.library.folderPane.readPeriod")}</small>
        </h3>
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
                  className={coverColors(
                    hueByEntry.get(entry.id) ?? folder.hue,
                  )}
                  aria-hidden="true"
                  style={{ inlineSize: `${String((count / max) * 100)}%` }}
                />
                <small>{format.number(count)}</small>
              </button>
            </li>
          ))}
        </ul>
      </section>
      <DailyReadsChart
        days={Array.from({ length: 14 }, (_, day) =>
          days.map(({ hue, counts }) => ({ hue, count: counts[day] ?? 0 })),
        )}
        startLabel={start}
        endLabel={t("web.library.folderPane.today")}
      />
    </div>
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

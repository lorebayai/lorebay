"use client";

import { useTranslations } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Lock } from "lucide-react";
import { useState } from "react";
import styles from "./passes-on.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;

export type PassesOnPerson = {
  id: string;
  name: string;
  username?: string;
  /** True only when the server lists this person as newly gaining access to this space. */
  gainsAccess?: boolean;
};

export type PassesOnRow =
  | {
      kind: "space";
      id: string;
      name: string;
      isPrivate: boolean;
      owners: readonly PassesOnPerson[];
    }
  | {
      kind: "goal";
      id: string;
      title: string;
      spaceName?: string;
      recipient: PassesOnPerson;
    }
  | {
      kind: "questions";
      id: "questions";
      count: number;
    }
  | {
      kind: "hidden-space";
      id: string;
      count: number;
      toYou: boolean;
    }
  | {
      kind: "hidden-goal";
      id: "hidden-goals";
      count: number;
    }
  | {
      kind: "hidden-request";
      id: "hidden-requests";
      count: number;
    };

function isNewlyReadSpace(row: PassesOnRow) {
  return (
    row.kind === "space" &&
    row.isPrivate &&
    row.owners.some((owner) => owner.gainsAccess)
  );
}

function rowRank(row: PassesOnRow): number {
  if (isNewlyReadSpace(row)) return 0;
  if (row.kind === "space") return 1;
  if (row.kind === "goal") return 2;
  if (row.kind === "questions") return 3;
  return 4;
}

function createNameResolver(rows: readonly PassesOnRow[]) {
  const nameIds = new Map<string, Set<string>>();
  const track = (person: PassesOnPerson) => {
    if (!person.id) return;
    const ids = nameIds.get(person.name) ?? new Set<string>();
    ids.add(person.id);
    nameIds.set(person.name, ids);
  };
  for (const row of rows) {
    if (row.kind === "space") {
      for (const owner of row.owners) track(owner);
    } else if (row.kind === "goal") {
      track(row.recipient);
    }
  }
  return (person: PassesOnPerson) => {
    const collides = (nameIds.get(person.name)?.size ?? 0) > 1;
    return collides && person.username
      ? `${person.name} (@${person.username})`
      : person.name;
  };
}

/**
 * Shared "Passes on" list for member removal, Profile deletion, and CLI deletion.
 * One row per thing in fixed order: newly-read private spaces, other spaces,
 * goals, open questions (one row at most), and hidden items.
 */
export function PassesOn({ rows }: { rows: readonly PassesOnRow[] }) {
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const ordered = rows
    .filter((row) =>
      row.kind === "questions" ||
      row.kind === "hidden-space" ||
      row.kind === "hidden-goal" ||
      row.kind === "hidden-request"
        ? row.count > 0
        : true,
    )
    .toSorted((a, b) => rowRank(a) - rowRank(b));
  if (ordered.length === 0) return null;
  const resolveName = createNameResolver(ordered);
  const newlyReadCount = ordered.filter(isNewlyReadSpace).length;
  const initialLimit = Math.max(4, newlyReadCount);
  const hiddenCount = ordered.length - initialLimit;
  const visible = expanded ? ordered : ordered.slice(0, initialLimit);

  return (
    <section
      className={styles.root}
      aria-label={t("web.shell.passesOn.heading")}
    >
      <h3 className={styles.heading}>{t("web.shell.passesOn.heading")}</h3>
      <ul className={styles.list}>
        {visible.map((row) => {
          if (row.kind === "space") {
            const owners = row.owners
              .map((owner) => {
                const name = isolate(resolveName(owner));
                return owner.gainsAccess
                  ? t("web.shell.passesOn.canReadNow", { name })
                  : name;
              })
              .join(", ");
            return (
              <li key={`space:${row.id}`} className={styles.row}>
                <span className={styles.item}>
                  {row.isPrivate && (
                    <>
                      <Icon icon={Lock} className={styles.lock} aria-hidden />
                      <VisuallyHidden>
                        {t("web.shell.passesOn.privateSpaceLabel", {
                          name: isolate(row.name),
                        })}
                      </VisuallyHidden>
                    </>
                  )}
                  <bdi aria-hidden={row.isPrivate || undefined}>{row.name}</bdi>
                </span>
                <span className={styles.target}>{owners}</span>
              </li>
            );
          }
          if (row.kind === "goal") {
            return (
              <li key={`goal:${row.id}`} className={styles.row}>
                <span className={styles.item}>
                  <bdi>{row.title}</bdi>
                  {row.spaceName && (
                    <span className={styles.space}>
                      <bdi>{row.spaceName}</bdi>
                    </span>
                  )}
                </span>
                <span className={styles.target}>
                  <bdi>{resolveName(row.recipient)}</bdi>
                </span>
              </li>
            );
          }
          if (row.kind === "questions") {
            return (
              <li key={row.id} className={styles.row}>
                <span className={styles.item}>
                  {t("web.shell.passesOn.questions", { count: row.count })}
                </span>
                <span className={styles.target}>
                  {t("web.shell.passesOn.questionsOwner", { count: row.count })}
                </span>
              </li>
            );
          }
          if (row.kind === "hidden-space") {
            return (
              <li key={row.id} className={styles.row}>
                <span className={styles.item}>
                  {t("web.shell.passesOn.hiddenSpaces", { count: row.count })}
                </span>
                <span className={styles.target}>
                  {t(
                    row.toYou
                      ? "web.shell.passesOn.toYou"
                      : "web.shell.passesOn.toAnOwner",
                  )}
                </span>
              </li>
            );
          }
          if (row.kind === "hidden-goal") {
            return (
              <li key={row.id} className={styles.row}>
                <span className={styles.item}>
                  {t("web.shell.passesOn.hiddenGoals", { count: row.count })}
                </span>
                <span className={styles.target}>
                  {t("web.shell.passesOn.toAnOwner")}
                </span>
              </li>
            );
          }
          return (
            <li key={row.id} className={styles.row}>
              <span className={styles.item}>
                {t("web.shell.passesOn.hiddenRequests", { count: row.count })}
              </span>
              <span className={styles.target}>
                {t("web.shell.passesOn.toAnOwner")}
              </span>
            </li>
          );
        })}
      </ul>
      {!expanded && hiddenCount > 0 && (
        <button
          type="button"
          className={styles.showAll}
          onClick={() => {
            setExpanded(true);
          }}
        >
          {t("web.shell.passesOn.showAll", { count: ordered.length })}
        </button>
      )}
    </section>
  );
}

"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Icon } from "@lorebay/ui/icon";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Lock } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import styles from "./passes-on.module.css";

const isolate = (value: string) => `\u2068${value}\u2069`;

export type PassesOnPerson = {
  id: string;
  name: string;
  username?: string;
  /** True only when the server lists this person as newly gaining access to this space. */
  gainsAccess?: boolean;
};

export type AlsoEndsRow = {
  id: string;
  label: ReactNode;
  value: ReactNode;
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
      kind: "requests";
      id: "requests";
      count: number;
      recipients: readonly PassesOnPerson[];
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

function isAlwaysShown(row: PassesOnRow) {
  return (
    (row.kind === "space" &&
      row.isPrivate &&
      row.owners.some((owner) => owner.gainsAccess)) ||
    (row.kind === "hidden-space" && row.toYou)
  );
}

function rowKey(row: PassesOnRow) {
  return `${row.kind}:${row.id}`;
}

function rowRank(row: PassesOnRow): number {
  if (
    row.kind === "space" &&
    row.isPrivate &&
    row.owners.some((owner) => owner.gainsAccess)
  ) {
    return 0;
  }
  if (row.kind === "space") return 1;
  if (row.kind === "goal") return 2;
  if (row.kind === "requests") return 3;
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
    } else if (row.kind === "requests") {
      for (const recipient of row.recipients) track(recipient);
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
 * Shared "Passes on" + expandable "Also ends" list for member removal,
 * Profile deletion, and CLI deletion.
 * Any row giving the viewer or anybody else new access to a private space always shows.
 */
export function PassesOn({
  rows,
  alsoEnds = [],
  headingLevel = "h3",
}: {
  rows: readonly PassesOnRow[];
  alsoEnds?: readonly AlsoEndsRow[];
  headingLevel?: "h2" | "h3";
}) {
  const Heading = headingLevel;
  const t = useTranslations();
  const [expanded, setExpanded] = useState(false);
  const focusFirstNewRef = useRef(false);
  const firstNewRowRef = useRef<HTMLLIElement>(null);

  const ordered = rows
    .filter((row) =>
      row.kind === "requests" ||
      row.kind === "hidden-space" ||
      row.kind === "hidden-goal" ||
      row.kind === "hidden-request"
        ? row.count > 0
        : true,
    )
    .toSorted((a, b) => rowRank(a) - rowRank(b));

  useEffect(() => {
    if (expanded && focusFirstNewRef.current) {
      focusFirstNewRef.current = false;
      firstNewRowRef.current?.focus();
    }
  }, [expanded]);

  if (ordered.length === 0 && alsoEnds.length === 0) return null;
  const resolveName = createNameResolver(ordered);
  const initialKeys = new Set(
    ordered.slice(0, 4).concat(ordered.filter(isAlwaysShown)).map(rowKey),
  );
  const hiddenPassesOn = ordered.filter((row) => !initialKeys.has(rowKey(row)));
  const hiddenCount = hiddenPassesOn.length + alsoEnds.length;
  const visible = expanded
    ? ordered
    : ordered.filter((row) => initialKeys.has(rowKey(row)));
  const firstNewPassesOnId =
    expanded && hiddenPassesOn[0] ? rowKey(hiddenPassesOn[0]) : undefined;
  const firstNewAlsoEndsId =
    expanded && !firstNewPassesOnId && alsoEnds[0] ? alsoEnds[0].id : undefined;

  return (
    <div className={styles.root}>
      {ordered.length > 0 && (
        <section
          className={styles.group}
          aria-label={t("web.shell.passesOn.heading")}
        >
          <Heading className={styles.heading}>
            {t("web.shell.passesOn.heading")}
          </Heading>
          <ul className={styles.list}>
            {visible.map((row) => {
              const key = rowKey(row);
              const rowProps =
                key === firstNewPassesOnId
                  ? { ref: firstNewRowRef, tabIndex: -1 }
                  : {};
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
                  <li key={key} className={styles.row} {...rowProps}>
                    <span className={styles.item}>
                      {row.isPrivate && (
                        <>
                          <span className={styles.lockWrap}>
                            <Icon
                              icon={Lock}
                              className={styles.lock}
                              aria-hidden
                            />
                          </span>
                          <VisuallyHidden>
                            {t("web.shell.passesOn.privateSpaceLabel", {
                              name: isolate(row.name),
                            })}
                          </VisuallyHidden>
                        </>
                      )}
                      <bdi aria-hidden={row.isPrivate || undefined}>
                        {row.name}
                      </bdi>
                    </span>
                    <span className={styles.target}>{owners}</span>
                  </li>
                );
              }
              if (row.kind === "goal") {
                return (
                  <li key={key} className={styles.row} {...rowProps}>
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
              if (row.kind === "requests") {
                const recipients = row.recipients
                  .map((person) => isolate(resolveName(person)))
                  .join(", ");
                return (
                  <li key={key} className={styles.row} {...rowProps}>
                    <span className={styles.item}>
                      {t("web.shell.passesOn.requests", { count: row.count })}
                    </span>
                    <span className={styles.target}>{recipients}</span>
                  </li>
                );
              }
              if (row.kind === "hidden-space") {
                return (
                  <li key={key} className={styles.row} {...rowProps}>
                    <span className={styles.item}>
                      {t("web.shell.passesOn.hiddenSpaces", {
                        count: row.count,
                      })}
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
                  <li key={key} className={styles.row} {...rowProps}>
                    <span className={styles.item}>
                      {t("web.shell.passesOn.hiddenGoals", {
                        count: row.count,
                      })}
                    </span>
                    <span className={styles.target}>
                      {t("web.shell.passesOn.toAnOwner")}
                    </span>
                  </li>
                );
              }
              return (
                <li key={key} className={styles.row} {...rowProps}>
                  <span className={styles.item}>
                    {t("web.shell.passesOn.hiddenRequests", {
                      count: row.count,
                    })}
                  </span>
                  <span className={styles.target}>
                    {t("web.shell.passesOn.toSomeoneElse")}
                  </span>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {expanded && alsoEnds.length > 0 && (
        <section
          className={styles.group}
          aria-label={t("web.shell.passesOn.alsoEndsHeading")}
        >
          <Heading className={styles.heading}>
            {t("web.shell.passesOn.alsoEndsHeading")}
          </Heading>
          <ul className={styles.list}>
            {alsoEnds.map((item) => {
              const rowProps =
                item.id === firstNewAlsoEndsId
                  ? { ref: firstNewRowRef, tabIndex: -1 }
                  : {};
              return (
                <li
                  key={item.id}
                  className={styles.row}
                  data-count=""
                  {...rowProps}
                >
                  <span className={styles.item}>{item.label}</span>
                  <span className={styles.target}>{item.value}</span>
                </li>
              );
            })}
          </ul>
        </section>
      )}
      {!expanded && hiddenCount > 0 && (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className={styles.showAll}
          onClick={() => {
            focusFirstNewRef.current = true;
            setExpanded(true);
          }}
        >
          {t("web.shell.passesOn.showMore", { count: hiddenCount })}
        </Button>
      )}
    </div>
  );
}

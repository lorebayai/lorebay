"use client";

import { ChevronDown, ChevronUp, LockOpen } from "lucide-react";
import { useTranslations } from "#translator";
import { type ReactNode, useId, useState } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { AgentMark, type AgentMarkProps } from "../agent-mark";
import { personFirstName, personInitials } from "../person-initials";
import type { ChangeSummaryPerson } from "./change-summary-data";
import styles from "./impact-summary.module.css";

const initialRows = 3;

export type ImpactRow = {
  id: string;
  label: string;
  detail?: ReactNode;
  href?: string;
  agent?: Pick<
    AgentMarkProps,
    "name" | "letter" | "tone" | "harness" | "provenance"
  >;
};

export type ImpactFigure = {
  id: string;
  count: number;
  label: string;
  tone?: "muted";
  rows?: readonly ImpactRow[];
};

export type ImpactTakeover = ChangeSummaryPerson & {
  rows: readonly ImpactRow[];
};

export type ImpactSummaryProps = {
  figures: readonly ImpactFigure[];
  takeovers?: readonly ImpactTakeover[];
  access?: readonly ImpactRow[];
  figureAside?: (openFigure: string | undefined) => ReactNode;
};

export function ImpactFace({
  name,
  photo,
}: Pick<ChangeSummaryPerson, "name" | "photo">) {
  return (
    <Avatar className={styles.face} aria-hidden="true">
      {photo && <AvatarImage src={photo} alt="" />}
      <AvatarFallback>{personInitials(name)}</AvatarFallback>
    </Avatar>
  );
}

function FigureValue({
  figure,
  open,
}: {
  figure: ImpactFigure;
  open?: boolean;
}) {
  const format = useFormats();
  return (
    <span className={styles.figureContent}>
      <span className={styles.value}>
        {format.number(figure.count)}
        {open !== undefined && <Icon icon={open ? ChevronUp : ChevronDown} />}
      </span>
      <span className={styles.label}>{figure.label}</span>
    </span>
  );
}

function ImpactRows({
  rows,
  total,
  id,
  heading,
}: {
  rows: readonly ImpactRow[];
  total?: number;
  id?: string;
  heading?: ReactNode;
}) {
  const t = useTranslations();
  const [all, setAll] = useState(false);
  if (rows.length === 0) return null;
  return (
    <div id={id} className={styles.list}>
      {heading && <p className={styles.listTitle}>{heading}</p>}
      <ul>
        {(all ? rows : rows.slice(0, initialRows)).map((row, index) => (
          <li
            key={row.id}
            tabIndex={all && index === initialRows ? -1 : undefined}
            ref={all && index === initialRows ? focusRevealed : undefined}
          >
            {row.agent && (
              <AgentMark
                {...row.agent}
                badge="corner"
                size="compact"
                hideName
                nested
              />
            )}
            {row.href ? (
              <a
                href={row.href}
                title={row.label}
                target="_blank"
                rel="noopener noreferrer"
              >
                <bdi>{row.label}</bdi>
              </a>
            ) : (
              <span title={row.label}>
                <bdi>{row.label}</bdi>
              </span>
            )}
            {row.detail && <span className={styles.detail}>{row.detail}</span>}
          </li>
        ))}
      </ul>
      {!all && rows.length > initialRows && (
        <Button
          variant="ghost"
          className={styles.textButton}
          onClick={() => {
            setAll(true);
          }}
        >
          {total !== undefined && total === rows.length
            ? t("ui.shared.impactSummary.showAllCount", { count: total })
            : t("ui.shared.impactSummary.showAll")}
        </Button>
      )}
    </div>
  );
}

function focusRevealed(row: HTMLLIElement | null) {
  row?.focus();
}

function ImpactPeople({
  people,
  open,
  toggle,
  panelId,
}: {
  people: readonly ImpactTakeover[];
  open?: string;
  toggle: (id: string) => void;
  panelId: string;
}) {
  const t = useTranslations();
  const format = useFormats();
  const firstNames = people.map((person) => personFirstName(person.name));
  const visiblePeople = people.slice(0, initialRows);
  const others = people.slice(initialRows);
  const current = people.find((person) => person.id === open);
  const renderPerson = (person: ImpactTakeover) => {
    const first = personFirstName(person.name);
    const shortName =
      firstNames.filter((name) => name === first).length > 1
        ? person.name
        : first;
    return (
      <Button
        key={person.id}
        type="button"
        variant="ghost"
        className={styles.person}
        aria-label={t("ui.shared.impactSummary.takesOver", {
          name: `\u2068${person.name}\u2069`,
        })}
        aria-expanded={open === person.id}
        aria-controls={panelId}
        onClick={() => {
          toggle(person.id);
        }}
      >
        <span className={styles.personContent}>
          <ImpactFace {...person} />
          <span title={person.name}>
            <bdi>
              {person.isYou ? t("ui.shared.impactSummary.you") : shortName}
            </bdi>
          </span>
          {person.organization && <small>{person.organization}</small>}
        </span>
      </Button>
    );
  };
  return (
    <section className={styles.people}>
      <Button
        variant="ghost"
        className={styles.textButton}
        aria-expanded={current != null || open === "others"}
        aria-controls={panelId}
        onClick={() => {
          const first = people[0];
          if (first)
            toggle(current?.id ?? (open === "others" ? "others" : first.id));
        }}
      >
        <span className={styles.actionText}>
          {t("ui.shared.impactSummary.whoTakesOver")}
          <Icon icon={current || open === "others" ? ChevronUp : ChevronDown} />
        </span>
      </Button>
      <div
        className={styles.faces}
        data-single={people.length === 1 || undefined}
      >
        {visiblePeople.map(renderPerson)}
        {others.length > 0 && (
          <Button
            className={styles.person}
            variant="ghost"
            aria-expanded={open === "others"}
            aria-controls={panelId}
            aria-label={t("ui.shared.impactSummary.otherPeople", {
              count: others.length,
            })}
            onClick={() => {
              toggle("others");
            }}
          >
            <span className={styles.personContent}>
              <span className={styles.more}>
                +{format.number(others.length)}
              </span>
              <span>{t("ui.shared.impactSummary.others")}</span>
            </span>
          </Button>
        )}
      </div>
      <div id={panelId}>
        {open === "others" && (
          <div className={styles.faces}>{others.map(renderPerson)}</div>
        )}
        {current && (
          <>
            {others.some((person) => person.id === current.id) && (
              <div className={styles.faces}>{others.map(renderPerson)}</div>
            )}
            <ImpactRows
              key={current.id}
              rows={current.rows}
              heading={t("ui.shared.impactSummary.goesTo", {
                name: `\u2068${current.name}\u2069`,
              })}
            />
          </>
        )}
      </div>
    </section>
  );
}

export function ImpactSummary({
  figures,
  takeovers = [],
  access = [],
  figureAside,
}: ImpactSummaryProps) {
  const t = useTranslations();
  const id = useId();
  const [open, setOpen] = useState<string>();
  const toggle = (next: string) => {
    setOpen(open === next ? undefined : next);
  };
  const displayed = figures
    .filter(({ count }) => count > 0)
    .slice(0, initialRows);
  const current = displayed.find((figure) => figure.id === open);
  return (
    <div className={styles.summary}>
      {displayed.length > 0 && (
        <div
          className={styles.figures}
          data-stack={displayed.some(({ count }) => count >= 1000) || undefined}
        >
          {displayed.map((figure) =>
            figure.rows?.length ? (
              <Button
                key={figure.id}
                className={styles.figure}
                variant="ghost"
                data-tone={figure.tone}
                aria-label={t("ui.shared.impactSummary.figureName", {
                  count: figure.count,
                  label: figure.label,
                })}
                aria-expanded={open === figure.id}
                aria-controls={`${id}-figure`}
                onClick={() => {
                  toggle(figure.id);
                }}
              >
                <FigureValue figure={figure} open={open === figure.id} />
              </Button>
            ) : (
              <div
                key={figure.id}
                className={styles.figure}
                data-tone={figure.tone}
              >
                <FigureValue figure={figure} />
              </div>
            ),
          )}
        </div>
      )}
      <div id={`${id}-figure`} hidden={!current}>
        {current?.rows && (
          <ImpactRows
            key={current.id}
            rows={current.rows}
            total={current.count}
          />
        )}
      </div>
      {figureAside?.(current?.id)}
      {takeovers.length > 0 && (
        <ImpactPeople
          people={takeovers}
          open={open}
          toggle={toggle}
          panelId={`${id}-people`}
        />
      )}
      {access.length > 0 && (
        <section className={styles.access}>
          <h3>
            <Icon icon={LockOpen} />
            {t("ui.shared.impactSummary.canNowRead")}
          </h3>
          <ImpactRows rows={access} />
        </section>
      )}
    </div>
  );
}

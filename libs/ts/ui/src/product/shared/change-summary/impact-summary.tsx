"use client";

import { ChevronDown, ChevronUp, LockOpen } from "lucide-react";
import { useTranslations } from "#translator";
import {
  type ReactNode,
  useId,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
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
  detailHref?: string;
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
  overflowRows?: readonly ImpactRow[];
  summaryRows?: readonly ImpactRow[];
};

export type ImpactTakeover = ChangeSummaryPerson & {
  rows: readonly ImpactRow[];
};

export type ImpactSummaryProps = {
  figures: readonly ImpactFigure[];
  takeovers?: readonly ImpactTakeover[];
  takeoverNotes?: readonly ImpactRow[];
  access?: readonly ImpactRow[];
  sectionHeadingLevel?: 2 | 3;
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
      </span>{" "}
      <span className={styles.label}>{figure.label}</span>
    </span>
  );
}

function ImpactRows({
  rows,
  heading,
  overflowRows = [],
  summaryRows = [],
  access,
}: {
  rows: readonly ImpactRow[];
  heading?: ReactNode;
  overflowRows?: readonly ImpactRow[];
  summaryRows?: readonly ImpactRow[];
  access?: boolean;
}) {
  const t = useTranslations();
  const [all, setAll] = useState(false);
  const revealed = all ? rows : rows.slice(0, initialRows);
  return (
    <div className={styles.list} data-access={access || undefined}>
      {heading && <p className={styles.listTitle}>{heading}</p>}
      {revealed.length > 0 && (
        <ul>
          {revealed.map((row, index) => (
            <ImpactListRow
              key={row.id}
              row={row}
              newlyShown={all && index === initialRows}
            />
          ))}
        </ul>
      )}
      {!all && rows.length > initialRows && (
        <Button
          variant="ghost"
          className={styles.textButton}
          onClick={() => {
            setAll(true);
          }}
        >
          {access
            ? t("ui.shared.impactSummary.showAll")
            : t("ui.shared.impactSummary.showAllCount", { count: rows.length })}
        </Button>
      )}
      {(overflowRows.length > 0 || summaryRows.length > 0) && (
        <ul>
          {overflowRows.map((row) => (
            <ImpactListRow key={row.id} row={row} />
          ))}
          {summaryRows.map((row) => (
            <ImpactListRow key={row.id} row={row} summary />
          ))}
        </ul>
      )}
    </div>
  );
}

function ImpactListRow({
  row,
  newlyShown,
  summary,
}: {
  row: ImpactRow;
  newlyShown?: boolean;
  summary?: boolean;
}) {
  return (
    <li
      data-summary={summary || undefined}
      tabIndex={newlyShown ? -1 : undefined}
      ref={newlyShown ? focusRevealed : undefined}
    >
      {row.agent && (
        <AgentMark
          {...row.agent}
          className={styles.mark}
          badge="corner"
          size="compact"
          hideName
          nested
        />
      )}
      {row.href ? (
        <a
          className={styles.rowName}
          href={row.href}
          title={row.label}
          target="_blank"
          rel="noopener noreferrer"
        >
          <bdi>{row.label}</bdi>
        </a>
      ) : (
        <span className={styles.rowName} title={row.label}>
          <bdi>{row.label}</bdi>
        </span>
      )}
      {row.detailHref ? (
        <a
          className={styles.detail}
          href={row.detailHref}
          title={typeof row.detail === "string" ? row.detail : undefined}
          target="_blank"
          rel="noopener noreferrer"
        >
          <bdi>{row.detail}</bdi>
        </a>
      ) : (
        row.detail && <span className={styles.detail}>{row.detail}</span>
      )}
    </li>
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
  notes,
  stacked,
  heading: Heading,
}: {
  people: readonly ImpactTakeover[];
  open?: string;
  toggle: (id: string) => void;
  panelId: string;
  notes: readonly ImpactRow[];
  stacked: boolean;
  heading: "h2" | "h3";
}) {
  const t = useTranslations();
  const format = useFormats();
  const faceRow = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const row = faceRow.current;
    if (!row) return;
    const names = [...row.getElementsByClassName(styles.personName ?? "")];
    const fit = () => {
      row.removeAttribute("data-compact");
      row.toggleAttribute(
        "data-compact",
        names.some((name) => name.scrollWidth > name.clientWidth),
      );
    };
    const resize = new ResizeObserver(fit);
    resize.observe(row);
    for (const name of names) resize.observe(name);
    const fonts = row.ownerDocument.fonts;
    fonts.addEventListener("loadingdone", fit);
    fit();
    return () => {
      resize.disconnect();
      fonts.removeEventListener("loadingdone", fit);
    };
  }, [people, t]);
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
    const takeover = t(
      person.isYou
        ? "ui.shared.impactSummary.youTakeOver"
        : "ui.shared.impactSummary.takesOver",
      { name: `\u2068${person.name}\u2069` },
    );
    return (
      <Button
        key={person.id}
        type="button"
        variant="ghost"
        className={styles.person}
        aria-expanded={open === person.id}
        aria-controls={panelId}
        onClick={() => {
          toggle(person.id);
        }}
      >
        <span className={styles.personContent} aria-hidden="true">
          <ImpactFace {...person} />
          <span className={styles.personWords}>
            <bdi className={styles.personName} title={person.name}>
              {person.isYou ? t("ui.shared.impactSummary.you") : shortName}
            </bdi>
            {person.organization && <small>{person.organization}</small>}
          </span>
        </span>
        <VisuallyHidden>
          {person.organization
            ? format.list(
                [takeover, `\u2068${person.organization}\u2069`],
                "comma",
              )
            : takeover}
        </VisuallyHidden>
      </Button>
    );
  };
  const renderTakeover = (person: ImpactTakeover) => (
    <ImpactRows
      key={person.id}
      rows={person.rows}
      heading={t("ui.shared.impactSummary.goesTo", {
        name: `\u2068${person.name}\u2069`,
      })}
    />
  );
  return (
    <section className={styles.people}>
      {people.length > 0 ? (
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
            <Icon
              icon={current || open === "others" ? ChevronUp : ChevronDown}
            />
          </span>
        </Button>
      ) : (
        <Heading className={styles.listTitle}>
          {t("ui.shared.impactSummary.whoTakesOver")}
        </Heading>
      )}
      <div
        ref={faceRow}
        className={styles.faces}
        data-single={people.length === 1 || undefined}
        data-stack={stacked || undefined}
        data-others={others.length > 0 || undefined}
        hidden={people.length === 0}
      >
        {visiblePeople.map(renderPerson)}
        {others.length > 0 && (
          <Button
            className={styles.person}
            variant="ghost"
            aria-expanded={open === "others"}
            aria-controls={panelId}
            onClick={() => {
              toggle("others");
            }}
          >
            <span className={styles.personContent}>
              <span className={styles.more}>
                {`+${format.number(others.length)}`}
              </span>{" "}
              <bdi className={styles.personName}>
                {t("ui.shared.impactSummary.others")}
              </bdi>
            </span>
          </Button>
        )}
      </div>
      <div id={panelId}>
        {open === "others" && others.map(renderTakeover)}
        {current && renderTakeover(current)}
      </div>
      {notes.length > 0 && <ImpactRows rows={notes} />}
    </section>
  );
}

export function ImpactSummary({
  figures,
  takeovers = [],
  takeoverNotes = [],
  access = [],
  sectionHeadingLevel = 3,
  figureAside,
}: ImpactSummaryProps) {
  const t = useTranslations();
  const id = useId();
  const [open, setOpen] = useState<string>();
  const Heading = sectionHeadingLevel === 2 ? "h2" : "h3";
  const toggle = (next: string) => {
    setOpen(open === next ? undefined : next);
  };
  const displayed = figures
    .filter(({ count }) => count > 0)
    .slice(0, initialRows);
  const current = displayed.find((figure) => figure.id === open);
  const stacked = displayed.some(({ count }) => count >= 1000);
  const aside = figureAside?.(current?.id);
  if (
    !displayed.length &&
    !takeovers.length &&
    !takeoverNotes.length &&
    !access.length &&
    !aside
  )
    return null;
  return (
    <div className={styles.summary} data-open={open != null || undefined}>
      {displayed.length > 0 && (
        <div className={styles.figures} data-stack={stacked || undefined}>
          {displayed.map((figure) =>
            figure.rows?.length ||
            figure.overflowRows?.length ||
            figure.summaryRows?.length ? (
              <Button
                key={figure.id}
                className={styles.figure}
                variant="ghost"
                data-tone={figure.tone}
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
      <div
        className={styles.figureFollowup}
        data-aside={Boolean(aside) || undefined}
        hidden={!current && !aside}
      >
        <div id={`${id}-figure`} hidden={!current}>
          {current && (
            <ImpactRows
              key={current.id}
              rows={current.rows ?? []}
              overflowRows={current.overflowRows}
              summaryRows={current.summaryRows}
            />
          )}
        </div>
        {aside}
      </div>
      {(takeovers.length > 0 || takeoverNotes.length > 0) && (
        <ImpactPeople
          people={takeovers}
          open={open}
          toggle={toggle}
          panelId={`${id}-people`}
          notes={takeoverNotes}
          stacked={stacked}
          heading={Heading}
        />
      )}
      {access.length > 0 && (
        <section className={styles.access}>
          <Heading className={styles.accessHeading}>
            <Icon icon={LockOpen} />
            {t("ui.shared.impactSummary.canNowRead")}
          </Heading>
          <ImpactRows rows={access} access />
        </section>
      )}
    </div>
  );
}

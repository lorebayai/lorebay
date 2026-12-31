"use client";

import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { ChevronRight, ExternalLink } from "lucide-react";
import { type MouseEventHandler, type ReactNode, useId } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { DialogFooter } from "../../../primitives/dialog";
import { Link } from "../../../primitives/link";
import { Tray, TrayHeader, type TrayProps } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { CheckPip } from "../../goals/check-pips";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { LinkGlyph } from "./link-glyph";
import {
  LinkReports,
  type LinkAccessReports,
  type LinkReportAction,
} from "./link-reports";
import styles from "./link-card.module.css";

export interface LinkDestination {
  title: string;
  source: string;
  kind?: string;
  host: string;
  /** The URL of the external work. Opens in a new tab. */
  href: string;
}

interface OpenLinkProps {
  link: LinkDestination;
}

function OpenLink({ link }: OpenLinkProps) {
  const t = useTranslations();
  return (
    <Button
      size="sm"
      render={<a href={link.href} target="_blank" rel="noopener noreferrer" />}
    >
      <span className={styles.openLabel}>
        {t("ui.compositions.linkCard.open")}
        <Icon icon={ExternalLink} className={styles.externalIcon} />
        <VisuallyHidden>
          {` ${t("ui.compositions.linkCard.openCompactSr", {
            title: `\u2068${link.title}\u2069`,
            source: link.source,
          })}`}
        </VisuallyHidden>
      </span>
    </Button>
  );
}

export interface LinkLineProps {
  link: LinkDestination;
  className?: string;
}

/** The compact link used in a task's supporting files. */
export function LinkLine({ link, className }: LinkLineProps) {
  return (
    <div className={partClassName(styles.line, className)}>
      <div className={styles.lineContent}>
        <span className={styles.lineGlyph}>
          <LinkGlyph href={link.href} />
        </span>
        <span className={styles.lineMain}>
          <span className={styles.lineTitle} title={link.title}>
            {link.title}
          </span>
          <span className={styles.lineHost}>{link.host}</span>
        </span>
        <OpenLink link={link} />
      </div>
    </div>
  );
}

export type LinkVersion =
  | { kind: "recorded"; commit: string; state: string }
  | { kind: "live"; statusAsOf: string; statusAge: string };

export interface LinkEvidence {
  check: string;
  copy: { asOf: string } & (
    | { href: string; onOpen?: never }
    | { href?: never; onOpen: MouseEventHandler<HTMLButtonElement> }
  );
}

export type LinkCardProps = Omit<TrayProps, "children"> & {
  link: LinkDestination;
  agent: Pick<AgentMarkProps, "name" | "tone" | "harness" | "provenance">;
  recordedFor: string;
  recordedAt: string;
  version: LinkVersion;
  /** The recorded access policy, including any person to ask. */
  access: string;
  summary?: string;
  evidence?: LinkEvidence;
  reports?: LinkAccessReports;
  reportAction?: LinkReportAction;
};

function EvidenceLine({ check, copy }: LinkEvidence) {
  const t = useTranslations();
  const renderCopy = (chunks: ReactNode) => {
    const label = (
      <span className={styles.copyLabel}>
        {chunks}
        <Icon icon={ChevronRight} className={styles.copyIcon} />
      </span>
    );
    return copy.href !== undefined ? (
      <Link className={styles.copy} href={copy.href}>
        {label}
      </Link>
    ) : (
      <Link
        className={styles.copy}
        render={<button type="button" onClick={copy.onOpen} />}
      >
        {label}
      </Link>
    );
  };

  return (
    <p className={styles.evidence}>
      {t.rich("ui.compositions.linkCard.evidenceLine", {
        checkText: check,
        date: copy.asOf,
        check: (chunks) => <span className={styles.check}>{chunks}</span>,
        pip: () => <CheckPip state="says" />,
        quote: (chunks) => <span>{chunks}</span>,
        copy: renderCopy,
      })}
    </p>
  );
}

function LinkCardActions({
  link,
  reportAction,
}: Pick<LinkCardProps, "link" | "reportAction">) {
  const t = useTranslations();

  const report = reportAction && (
    <Button
      key="report"
      variant="secondary"
      aria-pressed={reportAction.reported}
      pendingAnnouncement={
        reportAction.reported
          ? t("ui.compositions.linkCard.withdrawingReport")
          : t("ui.compositions.linkCard.reportingProblem")
      }
      onClick={() => reportAction.onChange(!reportAction.reported)}
    >
      {reportAction.reported
        ? t("ui.compositions.linkCard.withdrawReport")
        : t("ui.compositions.linkCard.cantOpen")}
    </Button>
  );
  // Render the Button directly so DialogFooter sees data-dialog-submit when ordering actions.
  const open = (
    <Button
      key="open"
      size="md"
      data-dialog-submit=""
      render={<a href={link.href} target="_blank" rel="noopener noreferrer" />}
    >
      <span className={styles.openLabel}>
        {t("ui.compositions.linkCard.openIn", { source: link.source })}
        <Icon icon={ExternalLink} className={styles.externalIcon} />
        <VisuallyHidden>
          {" "}
          {t("ui.compositions.linkCard.openNewTab")}
        </VisuallyHidden>
      </span>
    </Button>
  );

  return (
    <DialogFooter className={styles.actions} data-ends-as-dialog="">
      {report}
      {open}
    </DialogFooter>
  );
}

export function LinkCard({
  link,
  agent,
  recordedFor,
  recordedAt,
  version,
  access,
  summary,
  evidence,
  reports,
  reportAction,
  className,
  ...props
}: LinkCardProps) {
  const t = useTranslations();
  const titleId = useId();
  const pullRequestTitle =
    link.source === "GitHub" && /^(PR #[\d,]+) "(.+)"$/u.exec(link.title);

  return (
    <Tray
      className={partClassName(styles.root, className)}
      aria-labelledby={titleId}
      {...props}
    >
      <TrayHeader
        mark={<LinkGlyph href={link.href} />}
        heading={[link.source, link.kind].filter(Boolean).join(" · ")}
        actions={
          <span className={styles.host} title={link.host}>
            {link.host}
          </span>
        }
        className={styles.header}
      />
      <Card className={styles.card}>
        <h3 id={titleId} className={styles.title}>
          {pullRequestTitle ? (
            <>
              <span className={styles.reference}>{pullRequestTitle[1]}</span>{" "}
              {pullRequestTitle[2]}
            </>
          ) : (
            link.title
          )}
        </h3>
        <div className={styles.byline}>
          {t.rich("ui.compositions.linkCard.recordedByLine", {
            person: recordedFor,
            date: recordedAt,
            label: (chunks) => <span>{chunks}</span>,
            agent: () => <AgentMark {...agent} className={styles.agent} />,
            for: (chunks) => <span>{chunks}</span>,
            v: (value) => <bdi>{value}</bdi>,
          })}
        </div>
        {summary && (
          <p className={styles.summary}>
            <span>
              {t.rich("ui.compositions.linkCard.agentSummary", {
                name: agent.name,
                v: (value) => <bdi>{value}</bdi>,
              })}
            </span>{" "}
            "{summary}"
          </p>
        )}
        <div className={styles.facts}>
          {version.kind === "live" ? (
            <p className={styles.version}>
              {t.rich("ui.compositions.linkCard.liveStatus", {
                date: version.statusAsOf,
                age: version.statusAge,
                head: (chunks) => <span>{chunks}</span>,
                asOf: (chunks) => <span>{chunks}</span>,
              })}
            </p>
          ) : (
            <p className={styles.version}>
              {t.rich("ui.compositions.linkCard.commitLine", {
                commitHash: version.commit,
                state: version.state,
                date: recordedAt,
                head: (chunks) => <span>{chunks}</span>,
                commit: (chunks) => (
                  <span className={styles.commit}>{chunks}</span>
                ),
                asOf: (chunks) => <span>{chunks}</span>,
              })}
            </p>
          )}
          <p>{t("ui.compositions.linkCard.access", { access })}</p>
          {evidence && <EvidenceLine {...evidence} />}
        </div>
        <LinkReports
          reports={reports}
          action={reportAction}
          reportedAnnouncement={t(
            "ui.compositions.linkCard.reportedAnnouncement",
            {
              title: `\u2068${link.title}\u2069`,
              person: `\u2068${personFirstName(recordedFor)}\u2069`,
            },
          )}
        />
        <p className={styles.location}>
          {t("ui.compositions.linkCard.location", {
            source: link.source,
            brand: t("brand"),
          })}
        </p>
        <LinkCardActions link={link} reportAction={reportAction} />
      </Card>
    </Tray>
  );
}

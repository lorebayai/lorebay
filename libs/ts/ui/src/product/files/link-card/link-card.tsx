"use client";

import {
  ChevronRight,
  ExternalLink,
  FileText,
  GitPullRequest,
  Link as LinkIcon,
} from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEventHandler,
} from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Link } from "../../../primitives/link";
import { Tray, TrayHeader, type TrayProps } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { CheckPip } from "../../goals/check-pips";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import {
  LinkReports,
  type LinkAccessReports,
  type LinkReportAction,
} from "./link-reports";
import styles from "./link-card.module.css";

export interface LinkDestination {
  title: string;
  source: string;
  host: string;
  /** The URL of the external work. Opens in a new tab. */
  href: string;
}

const sources = new Map([
  ["GitHub", { icon: GitPullRequest, kind: "Pull request" }],
  ["Google Docs", { icon: FileText, kind: "Document" }],
  ["SharePoint", { icon: FileText, kind: "Document" }],
]);

function sourceDetails(source: string) {
  return sources.get(source) ?? { icon: LinkIcon, kind: "Link" };
}

interface OpenLinkProps {
  link: LinkDestination;
  compact?: boolean;
}

function OpenLink({ link, compact }: OpenLinkProps) {
  return (
    <Button
      className={styles.open}
      size={compact ? "sm" : "md"}
      render={<a href={link.href} target="_blank" rel="noopener noreferrer" />}
    >
      <span className={styles.openLabel}>
        {compact ? "Open" : `Open in ${link.source}`}
        <Icon icon={ExternalLink} className={styles.externalIcon} />
        <VisuallyHidden>
          {compact && ` ${link.title} in ${link.source}`} (opens in a new tab)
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
          <Icon icon={sourceDetails(link.source).icon} />
        </span>
        <span className={styles.lineMain}>
          <span className={styles.lineTitle} title={link.title}>
            {link.title}
          </span>
          <span className={styles.lineHost}>{link.host}</span>
        </span>
        <OpenLink link={link} compact />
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
  /** Keep the desktop action layout in a narrow tray. */
  presentation?: "auto" | "inline";
};

function EvidenceLine({ check, copy }: LinkEvidence) {
  const label = (
    <span className={styles.copyLabel}>
      copy as of {copy.asOf}
      <Icon icon={ChevronRight} className={styles.copyIcon} />
    </span>
  );

  return (
    <p className={styles.evidence}>
      <span className={styles.check}>
        Backs <CheckPip state="says" />
      </span>
      <span>"{check}" ·</span>
      {copy.href !== undefined ? (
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
      )}
    </p>
  );
}

function LinkCardActions({
  link,
  reportAction,
  presentation = "auto",
}: Pick<LinkCardProps, "link" | "reportAction" | "presentation">) {
  const actionsRef = useRef<HTMLDivElement>(null);
  const phoneOrder = useRef(false);
  const restoreFocus = useRef<HTMLElement | null>(null);
  const [openFirst, setOpenFirst] = useState(false);

  useLayoutEffect(() => {
    const actions = actionsRef.current;
    if (!actions) return;

    const updateOrder = () => {
      // Read the container query so the DOM and CSS use the same cutoff.
      const next =
        presentation === "auto" &&
        getComputedStyle(actions)
          .getPropertyValue("--link-card-open-first")
          .trim() === "1";
      if (next === phoneOrder.current) return;
      phoneOrder.current = next;
      const focused = document.activeElement;
      restoreFocus.current =
        focused instanceof HTMLElement && actions.contains(focused)
          ? focused
          : null;
      setOpenFirst(next);
    };

    updateOrder();
    const observer = new ResizeObserver(updateOrder);
    observer.observe(actions);
    return () => {
      observer.disconnect();
    };
  }, [presentation]);

  useLayoutEffect(() => {
    if (restoreFocus.current && document.activeElement === document.body) {
      restoreFocus.current.focus({ preventScroll: true });
    }
    restoreFocus.current = null;
  }, [openFirst]);

  const report = reportAction && (
    <Button
      key="report"
      className={styles.report}
      variant="ghost"
      aria-pressed={reportAction.reported}
      pendingAnnouncement={
        reportAction.reported
          ? "Withdrawing report"
          : "Reporting access problem"
      }
      onClick={() => reportAction.onChange(!reportAction.reported)}
    >
      {reportAction.reported ? "Withdraw my report" : "I can't open this"}
    </Button>
  );
  const open = <OpenLink key="open" link={link} />;

  return (
    <div className={styles.actions} ref={actionsRef}>
      {openFirst ? [open, report] : [report, open]}
    </div>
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
  presentation = "auto",
  className,
  ...props
}: LinkCardProps) {
  const titleId = useId();
  const { icon, kind } = sourceDetails(link.source);
  const pullRequestTitle =
    link.source === "GitHub" && /^(PR #[\d,]+) "(.+)"$/u.exec(link.title);

  return (
    <Tray
      className={partClassName(styles.root, className)}
      data-presentation={presentation}
      aria-labelledby={titleId}
      {...props}
    >
      <TrayHeader
        icon={icon}
        heading={`${link.source} · ${kind}`}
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
          <span>Recorded by</span>
          <AgentMark {...agent} className={styles.agent} />
          <span>
            for {recordedFor} · {recordedAt}
          </span>
        </div>
        {summary && (
          <p className={styles.summary}>
            <span>{agent.name}'s summary:</span> "{summary}"
          </p>
        )}
        <div className={styles.facts}>
          {version.kind === "live" ? (
            <p className={styles.version}>
              <span>Live link · follows the latest ·</span>{" "}
              <span>
                status as of {version.statusAsOf} ({version.statusAge})
              </span>
            </p>
          ) : (
            <p className={styles.version}>
              <span>At commit</span>{" "}
              <span className={styles.commit}>{version.commit}</span>{" "}
              <span>
                · {version.state}, as of {recordedAt}
              </span>
            </p>
          )}
          <p>Who can open it: {access}</p>
          {evidence && <EvidenceLine {...evidence} />}
        </div>
        <LinkReports
          reports={reports}
          action={reportAction}
          reportedAnnouncement={`Reported that you can't open ${link.title}. ${recordedFor.split(" ")[0] ?? recordedFor} is told.`}
        />
        <p className={styles.location}>
          Lives in {link.source}. Lorebay does not preview it.
        </p>
        <LinkCardActions
          link={link}
          reportAction={reportAction}
          presentation={presentation}
        />
      </Card>
    </Tray>
  );
}

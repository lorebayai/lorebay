"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, OutcomeRefresh } from "@lorebay/ui/outcome-line";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useEffect,
  useId,
  useRef,
  type ReactNode,
  type RefObject,
} from "react";
import { followRouteLink } from "../../../../shell/route-navigation";
import {
  removalSentence,
  type PersonalContextRemoval,
  type PersonalContextWriter,
} from "./personal-context-model";
import type { PersonalContextSession } from "./personal-context-session";
import css from "./personal-context.module.css";

export type LinkToAgents = {
  href?: string;
  onNavigate?: (href: string) => void;
};

export function WriterLine({
  writer,
  at,
  approvedBy,
  now,
}: {
  writer: PersonalContextWriter;
  at: string;
  approvedBy?: string;
  now?: number;
}) {
  const t = useTranslations();
  return (
    <p className={css.writer}>
      {writer.kind === "agent" ? (
        <AgentMark
          name={writer.name}
          harness={writer.vendor?.code ?? writer.vendor?.name}
          badge="corner"
        />
      ) : (
        <ActorMark actor={{ kind: "person", name: writer.name }} />
      )}
      <span>
        {approvedBy ? (
          t.rich("web.library.personalContext.approvedBy", {
            name: approvedBy,
            when: () => (
              <RelativeTime dateTime={at} variant="sentence" now={now} />
            ),
            person: (name) => <bdi>{name}</bdi>,
          })
        ) : (
          <RelativeTime dateTime={at} variant="sentence" now={now} />
        )}
      </span>
    </p>
  );
}

export function PlainText({ children }: { children: ReactNode }) {
  return (
    <p className={css.text} data-prose="" dir="auto">
      {children}
    </p>
  );
}

export function SaveDisclosure({
  approveLead,
  agents,
  newTab = false,
}: {
  approveLead?: boolean;
  agents: LinkToAgents;
  newTab?: boolean;
}) {
  const t = useTranslations();
  const { href, onNavigate } = agents;
  return (
    <p className={css.disclosure}>
      {t.rich(
        approveLead
          ? "web.library.personalContext.disclosureApprove"
          : "web.library.personalContext.disclosure",
        {
          agents: (label) =>
            href ? (
              newTab ? (
                <Link
                  variant="prose"
                  href={href}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  {label}
                </Link>
              ) : (
                <Link
                  variant="prose"
                  href={href}
                  onClick={(event) => {
                    followRouteLink(event, href, onNavigate);
                  }}
                >
                  {label}
                </Link>
              )
            ) : (
              label
            ),
        },
      )}
    </p>
  );
}

export function Removals({
  removed,
}: {
  removed: readonly PersonalContextRemoval[];
}) {
  const t = useTranslations();
  const format = useFormats();
  if (!removed.length) return null;
  return (
    <Notice tone="warning" variant="boxed" role="status">
      {removed.map((removal, index) => (
        <span key={index} className={css.removal}>
          {removalSentence(t, format, removal)}
        </span>
      ))}
    </Notice>
  );
}

/** Shows how the last call ended, and brings the line into view. */
export function StepOutcome({
  session,
  onRetry,
  onReadAgain,
  onReload,
  hideOutcome,
  canRetry = true,
}: {
  session: PersonalContextSession;
  onRetry?: () => void;
  onReadAgain?: () => void;
  onReload?: () => void;
  hideOutcome?: boolean;
  canRetry?: boolean;
}) {
  const t = useTranslations();
  const line = useRef<HTMLDivElement>(null);
  const { outcome, readFailure, readAgain } = session;
  const visibleOutcome = hideOutcome ? undefined : outcome;
  useEffect(() => {
    if (visibleOutcome) line.current?.scrollIntoView({ block: "nearest" });
  }, [visibleOutcome]);
  return (
    <div ref={line} className={css.outcome}>
      <OutcomeRefresh.Provider value={session.checkAgain}>
        <OutcomeLine
          outcome={visibleOutcome}
          onRetry={
            canRetry && visibleOutcome?.retry
              ? (onRetry ?? visibleOutcome.retry)
              : undefined
          }
          action={
            visibleOutcome?.readAgain
              ? {
                  label: t("web.library.personalContext.readAgain"),
                  onClick: onReadAgain ?? readAgain,
                }
              : visibleOutcome?.kind === "unknown" && onReload
                ? {
                    label: t("web.library.personalContext.reload"),
                    onClick: onReload,
                  }
                : undefined
          }
        />
      </OutcomeRefresh.Provider>
      <OutcomeLine outcome={readFailure} onRetry={readAgain} />
    </div>
  );
}

/** One step of the panel. A step the person moved to takes focus at its title. */
export function PanelStep({
  title,
  titleHidden = false,
  moved,
  headingRef,
  children,
}: {
  title: string;
  titleHidden?: boolean;
  moved: boolean;
  headingRef?: RefObject<HTMLHeadingElement | null>;
  children: ReactNode;
}) {
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    if (!moved) return;
    heading.current?.focus({ preventScroll: true });
    heading.current?.scrollIntoView({ block: "start" });
  }, [moved]);
  const name = (
    <h3
      id={id}
      ref={(element) => {
        heading.current = element;
        if (headingRef) headingRef.current = element;
      }}
      className={css.title}
      tabIndex={-1}
    >
      {title}
    </h3>
  );
  return (
    <section className={css.step} aria-labelledby={id}>
      {titleHidden ? <VisuallyHidden render={name} /> : name}
      {children}
    </section>
  );
}

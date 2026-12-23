"use client";

import { ActorMark } from "@lorebay/ui/actor-mark";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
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
  return (
    <p className={css.writer}>
      {writer.kind === "agent" ? (
        <AgentMark
          name={writer.name}
          harness={writer.vendor?.code ?? writer.vendor?.name}
        />
      ) : (
        <ActorMark actor={{ kind: "person", name: writer.name }} />
      )}
      <span>
        <RelativeTime dateTime={at} variant="sentence" now={now} />
        {approvedBy && ` · approved by ${approvedBy}`}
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
  lead,
  text,
  agents,
}: {
  lead?: string;
  text: string;
  agents: LinkToAgents;
}) {
  const { href, onNavigate } = agents;
  const name = "My agents";
  const at = href ? text.indexOf(name) : -1;
  const content =
    at < 0 || !href ? (
      text
    ) : (
      <>
        {text.slice(0, at)}
        <Link
          variant="prose"
          href={href}
          onClick={(event) => {
            followRouteLink(event, href, onNavigate);
          }}
        >
          {name}
        </Link>
        {text.slice(at + name.length)}
      </>
    );
  return (
    <p className={css.disclosure}>
      {lead ? `${lead} ` : null}
      {content}
    </p>
  );
}

export function Removals({
  removed,
}: {
  removed: readonly PersonalContextRemoval[];
}) {
  if (!removed.length) return null;
  return (
    <Notice tone="warning" variant="boxed" role="status">
      {removed.map((removal, index) => (
        <span key={index} className={css.removal}>
          {removalSentence(removal)}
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
}: {
  session: PersonalContextSession;
  onRetry?: () => void;
  onReadAgain?: () => void;
  onReload?: () => void;
  hideOutcome?: boolean;
}) {
  const line = useRef<HTMLDivElement>(null);
  const { outcome, readFailure, readAgain } = session;
  const visibleOutcome = hideOutcome ? undefined : outcome;
  useEffect(() => {
    if (visibleOutcome) line.current?.scrollIntoView({ block: "nearest" });
  }, [visibleOutcome]);
  return (
    <div ref={line} className={css.outcome}>
      <OutcomeLine
        outcome={visibleOutcome}
        onRetry={visibleOutcome?.retry && (onRetry ?? visibleOutcome.retry)}
        action={
          visibleOutcome?.readAgain
            ? { label: "Read it again", onClick: onReadAgain ?? readAgain }
            : visibleOutcome?.kind === "unknown" && onReload
              ? { label: "Reload", onClick: onReload }
              : undefined
        }
      />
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

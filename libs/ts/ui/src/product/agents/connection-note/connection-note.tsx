"use client";

import { useTranslations } from "#translator";
import {
  Clock,
  ExternalLink,
  Eye,
  Hourglass,
  Lock,
  LogIn,
  Unplug,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Link } from "../../../primitives/link";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { cx } from "../../../styles/cx";
import { ManualCopy } from "../../shared/manual-copy";
import styles from "./connection-note.module.css";

const stateLabels = {
  "needs-sign-in": "ui.agents.connectionNote.needsSignIn",
  waiting: "ui.agents.connectionNote.waiting",
  "reads-only": "ui.agents.connectionNote.readsOnly",
  unused: "ui.agents.connectionNote.unused",
  disconnected: "ui.agents.connectionNote.disconnected",
  held: "ui.agents.connectionNote.held",
} as const;

const stateIcons = {
  "needs-sign-in": LogIn,
  waiting: Hourglass,
  "reads-only": Eye,
  unused: Clock,
  disconnected: Unplug,
  held: Lock,
};

export type ConnectionNoteAction =
  | { kind: "link"; label: string; href: string }
  | { kind: "copy"; label: string; command: string; disabled?: boolean }
  | {
      kind: "open";
      label: string;
      onOpen: () => void | Promise<void>;
      disabled?: boolean;
    };

type SharedProps = {
  className?: string;
  /** Supply a remedy only if the current reader can act. */
  action?: ConnectionNoteAction;
};

type InlineProps = SharedProps & {
  variant?: "inline" | "phone";
  detail?: ReactNode;
} & (
    | { state: Exclude<keyof typeof stateLabels, "unused"> }
    | { state: "unused"; unusedFor: string }
  );

type AgentProps = SharedProps & {
  /** Render once above the agent view when every connected tool is held. */
  variant: "agent";
  state: "held" | "needs-sign-in";
  title: string;
  detail: ReactNode;
};

export type ConnectionNoteProps = InlineProps | AgentProps;

export function ConnectionNote(props: ConnectionNoteProps) {
  const t = useTranslations();
  const { action, className, detail, state, variant = "inline" } = props;
  const glyph = stateIcons[state];
  const fix = action && (
    <Remedy
      key={`${state}:${action.kind}:${action.kind === "copy" ? action.command : action.label}`}
      action={action}
      placement={variant}
      primary={variant === "agent" && state === "held"}
    />
  );

  if (props.variant === "agent") {
    return (
      <div className={cx(styles.banner, className)} data-variant="agent">
        <span className={styles.bannerMark}>
          <Icon icon={glyph} className={styles.bannerIcon} />
        </span>
        <div className={styles.bannerText} role="status">
          <p className={styles.bannerTitle}>{props.title}</p>
          <p className={styles.detail}>{detail}</p>
        </div>
        {fix}
      </div>
    );
  }

  const label =
    props.state === "unused"
      ? t(stateLabels.unused, { duration: props.unusedFor })
      : t(stateLabels[props.state]);

  return (
    <div className={cx(styles.container, className)} data-variant={variant}>
      <div className={styles.note}>
        <Icon icon={glyph} className={styles.icon} />
        <p className={styles.detail} role="status">
          <strong>{label}</strong>
          {detail != null && <> · {detail}</>}
        </p>
        {fix}
      </div>
    </div>
  );
}

function Remedy({
  action,
  placement,
  primary,
}: {
  action: ConnectionNoteAction;
  placement: "inline" | "phone" | "agent";
  primary: boolean;
}) {
  if (action.kind === "link") {
    if (placement === "phone") {
      return (
        <Button
          render={<a href={action.href} />}
          leadingIcon={ExternalLink}
          className={styles.action}
        >
          {action.label}
        </Button>
      );
    }

    return (
      <Link href={action.href} className={cx(styles.action, styles.link)}>
        {action.label}
        <Icon icon={ExternalLink} className={styles.linkIcon} />
      </Link>
    );
  }

  return (
    <RemedyButton
      action={action}
      primary={primary}
      size={placement === "inline" ? "sm" : "md"}
    />
  );
}

function RemedyButton({
  action,
  primary,
  size,
}: {
  action: Exclude<ConnectionNoteAction, { kind: "link" }>;
  primary: boolean;
  size: "sm" | "md";
}) {
  const t = useTranslations();
  const [phase, setPhase] = useState<"idle" | "working" | "copied" | "failed">(
    "idle",
  );
  const [manualAttempt, setManualAttempt] = useState(0);
  const running = useRef(false);
  const working = phase === "working";
  const opening = working && action.kind === "open";

  useEffect(() => {
    if (phase !== "copied") return;
    const timer = window.setTimeout(() => {
      setPhase("idle");
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [phase]);

  async function run() {
    if (action.disabled || running.current || phase === "copied") return;

    running.current = true;
    setPhase("working");
    try {
      if (action.kind === "copy") {
        await navigator.clipboard.writeText(action.command);
        setPhase("copied");
      } else {
        await action.onOpen();
        setPhase("idle");
      }
    } catch {
      if (action.kind === "copy") setManualAttempt((attempt) => attempt + 1);
      setPhase("failed");
    } finally {
      running.current = false;
    }
  }

  const openFailed = phase === "failed" && action.kind === "open";
  const failure = t("ui.agents.connectionNote.openFailed");

  return (
    <div className={styles.action}>
      <Button
        className={styles.button}
        size={size}
        variant={primary ? "primary" : "secondary"}
        disabled={action.disabled}
        aria-disabled={working || undefined}
        aria-busy={working || undefined}
        successful={phase === "copied"}
        successLabel={
          action.kind === "copy"
            ? t("ui.agents.connectionNote.copied")
            : undefined
        }
        onClick={() => void run()}
      >
        <span className={styles.buttonLabel}>
          <span
            className={opening ? styles.reservedLabel : undefined}
            aria-hidden={opening || undefined}
          >
            {action.label}
          </span>
          {opening && (
            <span className={styles.opening}>
              <Spinner className={styles.inlineSpinner} />
              {t("ui.agents.connectionNote.opening")}
            </span>
          )}
        </span>
      </Button>
      <VisuallyHidden role="status">
        {phase === "copied"
          ? t("ui.agents.connectionNote.copied")
          : openFailed
            ? failure
            : opening
              ? t("ui.agents.connectionNote.opening")
              : ""}
      </VisuallyHidden>
      {openFailed && (
        <p className={styles.failure} aria-hidden="true">
          {failure}
        </p>
      )}
      {phase === "failed" && action.kind === "copy" && (
        <ManualCopy
          key={manualAttempt}
          className={styles.copyFallback}
          value={action.command}
          label={t("ui.agents.connectionNote.commandToCopyByHand")}
        />
      )}
    </div>
  );
}

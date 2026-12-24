"use client";

import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { Check, ChevronRight, Copy } from "lucide-react";
import type { ReactNode, Ref } from "react";
import { Icon } from "../../../icon";
import { cx } from "../../../styles/cx";
import { Button } from "../../../primitives/button";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { ManualCopy } from "../../shared/manual-copy";
import styles from "./setup-card.module.css";

export type SetupCardData = {
  tool: string;
  space: string;
  agent: string;
};

export type SetupStep = "connect" | "join" | "optional";
export type SetupActivity = "connecting" | "copying" | "copied" | "waiting";

export type SetupStepsProps = {
  data: SetupCardData;
  step: SetupStep;
  activity?: SetupActivity;
  /** Omit the size to use the standalone card layout. */
  size?: "S" | "M" | "L";
  /** Checks step 1 when the step is optional. */
  connected?: boolean;
  /** Renders plain step words and descriptions without links or buttons. */
  plain?: boolean;
  goalHref: string;
  connectHref: string;
  setupCardLine?: ReactNode;
  defaultBringYourOwnOpen?: boolean;
  onConnect?: () => void;
  onCopy?: () => void;
  actionRef?: Ref<HTMLButtonElement>;
  message?: string;
  /** The join prompt to show for hand copying after the clipboard refuses it. */
  manualPrompt?: string;
};

function NextLink({ href, children }: { href: string; children: ReactNode }) {
  return (
    <a href={href} className={styles.go}>
      {children}
      <Icon icon={ChevronRight} className={styles.chevron} />
    </a>
  );
}

function Step({
  number,
  children,
  current,
  done,
  description,
  action,
}: {
  number: number;
  children: ReactNode;
  current?: boolean;
  done?: boolean;
  description?: ReactNode;
  action?: ReactNode;
}) {
  return (
    <li
      value={number}
      aria-current={current ? "step" : undefined}
      data-done={done ? "" : undefined}
    >
      <span className={styles.number} aria-hidden="true">
        {done ? <Icon icon={Check} className={styles.stepCheck} /> : number}
      </span>
      <span className={styles.label}>
        <span>
          {children}
          {done && <VisuallyHidden>, done</VisuallyHidden>}
        </span>
        {description && <small>{description}</small>}
      </span>
      {action && <span className={styles.action}>{action}</span>}
    </li>
  );
}

function OptionalSteps({
  goalHref,
  defaultOpen,
  note,
  children,
}: {
  goalHref: string;
  defaultOpen?: boolean;
  /** Makes the whole row the button, with this at its end while closed. */
  note?: string;
  children: ReactNode;
}) {
  return (
    <ul role="list" className={styles.lines}>
      <li>
        <Collapsible defaultOpen={defaultOpen}>
          <CollapsibleTrigger className={cx(styles.go, note && styles.quiet)}>
            <span>Bring your own agent</span>
            {note && <span className={styles.quietNote}>{note}</span>}
            <Icon icon={ChevronRight} className={styles.chevron} />
          </CollapsibleTrigger>
          <CollapsiblePanel>{children}</CollapsiblePanel>
        </Collapsible>
      </li>
      {goalHref && (
        <li>
          <NextLink href={goalHref}>Set a goal</NextLink>
        </li>
      )}
    </ul>
  );
}

function OwnAgentLines({ connectHref }: { connectHref: string }) {
  return (
    <ol role="list" className={styles.substeps}>
      <Step number={1}>
        {connectHref ? (
          <NextLink href={connectHref}>Connect your tool</NextLink>
        ) : (
          "Connect your tool"
        )}
      </Step>
      <Step number={2}>Paste the join prompt</Step>
    </ol>
  );
}

export function SetupSteps(props: SetupStepsProps) {
  return <SetupStepsContent {...props} />;
}

export function SetupStepsContent({
  joinAction,
  card = false,
  ...props
}: SetupStepsProps & {
  joinAction?: ReactNode;
  /** The setup card's own form: no progress bar, and a line at every size. */
  card?: boolean;
}) {
  const {
    step,
    activity,
    data,
    size,
    connected,
    plain = false,
    goalHref,
    connectHref,
    setupCardLine,
    defaultBringYourOwnOpen,
    onConnect,
    onCopy,
    actionRef,
    message,
    manualPrompt,
  } = props;
  const quiet = card && !plain && step === "optional";
  if (step === "optional" && !plain && !quiet)
    return (
      <div className={styles.contents} data-size={size}>
        <OptionalSteps
          goalHref={goalHref}
          defaultOpen={defaultBringYourOwnOpen}
        >
          <OwnAgentLines connectHref={connectHref} />
        </OptionalSteps>
        {setupCardLine}
      </div>
    );

  const joining = !plain && (step === "join" || (quiet && connected));
  const both = plain || size !== "S" || quiet;
  const copied = activity === "copied";
  const waiting =
    !plain && (!size || card) && (copied || activity === "waiting");
  const joinDescription = waiting ? (
    <>
      <Spinner aria-hidden="true" className={styles.spinner} />
      <span>
        Waiting for your agent to join <bdi>{data.space}</bdi>…
      </span>
    </>
  ) : (
    <span>
      Paste it in <bdi>{data.tool}</bdi>. Your agent joins{" "}
      <bdi>{data.space}</bdi>.
    </span>
  );
  const connectDescription = "Claude, Claude Code or Codex";
  const connectedDescription = card
    ? "Connected"
    : size && size !== "S"
      ? `${data.tool} is connected`
      : undefined;
  const firstDescription = plain
    ? connectDescription
    : joining
      ? connectedDescription
      : size === "S" && !card
        ? undefined
        : connectDescription;
  const secondDescribed =
    plain || (size !== "S" && (joining || size === "L")) || (card && joining);
  const steps = (
    <ol
      role="list"
      className={styles.steps}
      data-plain={plain ? "" : undefined}
    >
      {(both || !joining) && (
        <Step
          number={1}
          current={!plain && !joining}
          done={joining}
          description={firstDescription}
          action={
            plain ? undefined : joining ? (
              !size && (
                <span className={styles.note}>{data.tool} is connected</span>
              )
            ) : (
              <Button
                ref={actionRef}
                variant="primary"
                size={size ? "sm" : undefined}
                disabled={activity === "connecting" || !onConnect}
                focusableWhenDisabled={activity === "connecting"}
                onClick={onConnect}
              >
                {activity === "connecting" ? (
                  <span className={styles.pending}>
                    <Spinner aria-hidden="true" className={styles.spinner} />
                    Connecting…
                  </span>
                ) : (
                  "Connect your tool"
                )}
              </Button>
            )
          }
        >
          Connect your tool
        </Step>
      )}
      {(both || joining) && (
        <Step
          number={2}
          current={!plain && joining}
          description={secondDescribed ? joinDescription : undefined}
          action={
            !plain &&
            joining &&
            (joinAction ?? (
              <Button
                ref={actionRef}
                variant="primary"
                size={size ? "sm" : undefined}
                leadingIcon={Copy}
                successful={copied}
                successLabel="Copied"
                loading={activity === "copying"}
                disabled={!onCopy}
                onClick={onCopy}
              >
                Copy the join prompt
              </Button>
            ))
          }
        >
          Paste the join prompt
        </Step>
      )}
      {!quiet && (plain || (size !== "S" && (!card || goalHref))) && (
        <Step
          number={3}
          description={
            plain || size === "L"
              ? "Done once any goal exists in your spaces."
              : undefined
          }
        >
          Set a goal <span className={styles.note}>· optional</span>
        </Step>
      )}
    </ol>
  );
  const notes = !plain && (
    <>
      {message && (
        <p className={styles.message} role="status">
          {message}
        </p>
      )}
      {manualPrompt && (
        <ManualCopy value={manualPrompt} label="Join prompt to copy by hand" />
      )}
    </>
  );
  return (
    <div
      className={styles.contents}
      data-size={size}
      data-card={card ? "" : undefined}
    >
      {!plain && !card && (
        <div
          className={styles.progress}
          role="img"
          aria-label={`${joining ? "1" : "0"} of 2 required steps done`}
        >
          <span data-done={joining ? "" : undefined} />
          <span />
        </div>
      )}
      {quiet ? (
        <OptionalSteps
          goalHref={goalHref}
          defaultOpen={defaultBringYourOwnOpen}
          note={
            joining
              ? "Paste the join prompt"
              : "Connect your tool · Paste the join prompt"
          }
        >
          <div className={styles.quietPanel}>
            {steps}
            {notes}
          </div>
        </OptionalSteps>
      ) : (
        steps
      )}
      {!plain && !quiet && !joining && (!size || card) && goalHref && (
        <p className={styles.alternative}>
          <NextLink href={goalHref}>Or set a goal first</NextLink>
        </p>
      )}
      {setupCardLine}
      {!quiet && notes}
    </div>
  );
}

"use client";

import {
  Collapsible,
  CollapsiblePanel,
  CollapsibleTrigger,
} from "@ui-sdk/react/collapsible";
import { Check, ChevronRight, Copy } from "lucide-react";
import type { ReactNode, Ref } from "react";
import { Icon } from "../../../icon";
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
  connectHref,
  goalHref,
  defaultBringYourOwnOpen,
}: SetupStepsProps) {
  return (
    <ul role="list" className={styles.lines}>
      <li>
        <Collapsible defaultOpen={defaultBringYourOwnOpen}>
          <CollapsibleTrigger className={styles.go}>
            Bring your own agent
            <Icon icon={ChevronRight} className={styles.chevron} />
          </CollapsibleTrigger>
          <CollapsiblePanel>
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
          </CollapsiblePanel>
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

export function SetupSteps(props: SetupStepsProps) {
  return <SetupStepsContent {...props} />;
}

export function SetupStepsContent({
  joinAction,
  ...props
}: SetupStepsProps & { joinAction?: ReactNode }) {
  const {
    step,
    activity,
    data,
    size,
    plain = false,
    goalHref,
    setupCardLine,
    onConnect,
    onCopy,
    actionRef,
    message,
    manualPrompt,
  } = props;
  if (step === "optional" && !plain)
    return (
      <div className={styles.contents} data-size={size}>
        <OptionalSteps {...props} />
        {setupCardLine}
      </div>
    );

  const joining = !plain && step === "join";
  const copied = activity === "copied";
  const waiting = !plain && !size && (copied || activity === "waiting");
  const joinDescription = waiting ? (
    <>
      <Spinner aria-hidden="true" className={styles.spinner} />
      Waiting for your agent to join {data.space}…
    </>
  ) : (
    <>
      Paste it in {data.tool}. Your agent joins {data.space}.
    </>
  );
  const connectDescription = "Claude app, Claude Code or Codex";
  return (
    <div className={styles.contents} data-size={size}>
      {!plain && (
        <div
          className={styles.progress}
          role="img"
          aria-label={`${joining ? "1" : "0"} of 2 required steps done`}
        >
          <span data-done={joining ? "" : undefined} />
          <span />
        </div>
      )}
      <ol
        role="list"
        className={styles.steps}
        data-plain={plain ? "" : undefined}
      >
        {(plain || size !== "S" || !joining) && (
          <Step
            number={1}
            current={!plain && !joining}
            done={joining}
            description={
              plain
                ? connectDescription
                : size === "S"
                  ? undefined
                  : joining
                    ? size && `${data.tool} is connected`
                    : connectDescription
            }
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
        {(plain || size !== "S" || joining) && (
          <Step
            number={2}
            current={!plain && joining}
            description={
              plain || (size !== "S" && (joining || size === "L"))
                ? joinDescription
                : undefined
            }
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
        {(plain || size !== "S") && (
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
      {!plain && !joining && !size && goalHref && (
        <p className={styles.alternative}>
          <NextLink href={goalHref}>Or set a goal first</NextLink>
        </p>
      )}
      {setupCardLine}
      {!plain && message && (
        <p className={styles.message} role="status">
          {message}
        </p>
      )}
      {!plain && manualPrompt && (
        <ManualCopy value={manualPrompt} label="Join prompt to copy by hand" />
      )}
    </div>
  );
}

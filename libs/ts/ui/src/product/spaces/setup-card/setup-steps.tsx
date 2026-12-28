"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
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
  const t = useTranslations();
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
          {done && (
            <VisuallyHidden>{t("ui.spaces.setup.stepDone")}</VisuallyHidden>
          )}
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
  note?: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  return (
    <ul role="list" className={styles.lines}>
      <li>
        <Collapsible defaultOpen={defaultOpen}>
          <CollapsibleTrigger className={cx(styles.go, note && styles.quiet)}>
            <span>{t("ui.spaces.setup.bringYourOwn")}</span>
            {note ? (
              <span className={styles.quietEnd}>
                <span className={styles.quietNote}>{note}</span>
                <Icon icon={ChevronRight} className={styles.chevron} />
              </span>
            ) : (
              <Icon icon={ChevronRight} className={styles.chevron} />
            )}
          </CollapsibleTrigger>
          <CollapsiblePanel>{children}</CollapsiblePanel>
        </Collapsible>
      </li>
      {goalHref && (
        <li>
          <NextLink href={goalHref}>{t("ui.spaces.setup.setGoal")}</NextLink>
        </li>
      )}
    </ul>
  );
}

function OwnAgentLines({ connectHref }: { connectHref: string }) {
  const t = useTranslations();
  return (
    <ol role="list" className={styles.substeps}>
      <Step number={1}>
        {connectHref ? (
          <NextLink href={connectHref}>
            {t("ui.spaces.setup.connectTool")}
          </NextLink>
        ) : (
          t("ui.spaces.setup.connectTool")
        )}
      </Step>
      <Step number={2}>{t("ui.spaces.setup.pastePrompt")}</Step>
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
  const t = useTranslations();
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
        {t.rich("ui.spaces.setup.waitingForAgent", {
          space: data.space,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </span>
    </>
  ) : (
    <span>
      {t.rich("ui.spaces.setup.pasteWhere", {
        tool: data.tool,
        space: data.space,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })}
    </span>
  );
  const connectDescription = t("ui.spaces.setup.supportedTools");
  const connectedDescription = card
    ? t("ui.spaces.setup.connected")
    : size && size !== "S"
      ? t.rich("ui.spaces.setup.toolConnected", {
          tool: data.tool,
          bdi: (chunks) => <bdi>{chunks}</bdi>,
        })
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
                <span className={styles.note}>
                  {t.rich("ui.spaces.setup.toolConnected", {
                    tool: data.tool,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </span>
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
                    {t("ui.spaces.setup.connecting")}
                  </span>
                ) : (
                  t("ui.spaces.setup.connectTool")
                )}
              </Button>
            )
          }
        >
          {t("ui.spaces.setup.connectTool")}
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
                successLabel={t("ui.spaces.setup.copied")}
                loading={activity === "copying"}
                disabled={!onCopy}
                onClick={onCopy}
              >
                {t("ui.spaces.setup.copyPrompt")}
              </Button>
            ))
          }
        >
          {t("ui.spaces.setup.pastePrompt")}
        </Step>
      )}
      {!quiet && (plain || (size !== "S" && (!card || goalHref))) && (
        <Step
          number={3}
          description={
            plain || size === "L"
              ? t("ui.spaces.setup.goalDescription")
              : undefined
          }
        >
          {t("ui.spaces.setup.setGoal")}{" "}
          <span className={styles.note}>{t("ui.spaces.setup.optional")}</span>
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
        <ManualCopy
          value={manualPrompt}
          label={t("ui.spaces.setup.manualPromptLabel")}
        />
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
          aria-label={t("ui.spaces.setup.progressLabel", {
            done: joining ? 1 : 0,
          })}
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
              ? t("ui.spaces.setup.pastePrompt")
              : t("ui.spaces.setup.quietNoteBoth")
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
          <NextLink href={goalHref}>{t("ui.spaces.setup.goalFirst")}</NextLink>
        </p>
      )}
      {setupCardLine}
      {!quiet && notes}
    </div>
  );
}

export function setupWords(t: Translate) {
  return {
    title: t("ui.spaces.setup.title"),
    titleProgress: (done: number) =>
      t("ui.spaces.setup.titleProgress", { done }),
    hide: t("ui.spaces.setup.hide"),
    bringYourOwn: t("ui.spaces.setup.bringYourOwn"),
    connectTool: t("ui.spaces.setup.connectTool"),
    pastePrompt: t("ui.spaces.setup.pastePrompt"),
    setGoal: t("ui.spaces.setup.setGoal"),
    copiedAnnounce: (tool: string) =>
      t("ui.spaces.setup.copiedAnnounce", { tool }),
    connectFailed: t("ui.spaces.setup.connectFailed"),
  };
}

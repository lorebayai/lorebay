"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { Check, ChevronRight, Copy, Plug } from "lucide-react";
import { useState, type ReactNode, type Ref } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../../primitives/disclosure";
import { Spinner } from "../../../primitives/spinner";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { HarnessLogo } from "../../agents/harness-logo";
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
  size?: "S" | "M" | "L";
  connected?: boolean;
  plain?: boolean;
  goalHref: string;
  onSetGoal?: () => void;
  connectHref: string;
  setupCardLine?: ReactNode;
  defaultBringYourOwnOpen?: boolean;
  offline?: boolean;
  tools?: readonly { id: string; label: string }[];
  onSelectTool?: (id: string) => void;
  moreContent?: ReactNode;
  onConnect?: () => void;
  onCopy?: () => void;
  actionRef?: Ref<HTMLButtonElement>;
  message?: string;
  manualPrompt?: string;
};

const primaryTools = new Set(["claude-app", "claude-code", "codex"]);

function ToolChoices({
  tools = [],
  onSelectTool,
  moreContent,
  offline,
  size,
}: SetupStepsProps) {
  const t = useTranslations();
  const phone = size === "S";
  const choices = (primary: boolean) =>
    tools
      .filter(({ id }) => primaryTools.has(id) === primary)
      .map(({ id, label }) => (
        <Button
          key={id}
          className={styles.tool}
          size={phone ? "touch" : "lg"}
          disabled={offline}
          onClick={() => onSelectTool?.(id)}
        >
          <span className={styles.toolLabel}>
            {id === "other" ? (
              <Icon icon={Plug} />
            ) : (
              <HarnessLogo
                harness={id}
                namedBy={label}
                presentation="nested"
                variant="brand"
                size="header"
              />
            )}
            <span>{label}</span>
          </span>
        </Button>
      ));
  const more = choices(false);
  return (
    <Disclosure className={styles.toolGrid}>
      {choices(true)}
      {(more.length > 0 || moreContent) && (
        <>
          <DisclosureTrigger variant="row" className={styles.more}>
            {phone ? t("ui.spaces.setup.moreTools") : t("ui.spaces.setup.more")}
          </DisclosureTrigger>
          <DisclosurePanel className={styles.morePanel}>
            <div className={styles.toolGrid}>
              {more}
              {moreContent && (
                <div className={styles.morePanel}>{moreContent}</div>
              )}
            </div>
          </DisclosurePanel>
        </>
      )}
    </Disclosure>
  );
}

function Step({
  number,
  done,
  current,
  open,
  onOpen,
  label,
  children,
}: {
  number: number;
  done?: boolean;
  current: boolean;
  open: boolean;
  onOpen: (open: boolean) => void;
  label: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  return (
    <li
      aria-current={current ? "step" : undefined}
      data-done={done || undefined}
    >
      <Disclosure open={open} onOpenChange={onOpen}>
        <DisclosureTrigger variant="row" className={styles.step}>
          <span className={styles.stepLabel}>
            <span className={styles.number} aria-hidden="true">
              {done ? <Icon icon={Check} /> : number}
            </span>
            <span>
              {label}
              {done && (
                <VisuallyHidden>{t("ui.spaces.setup.stepDone")}</VisuallyHidden>
              )}
            </span>
          </span>
        </DisclosureTrigger>
        <DisclosurePanel>
          <div className={styles.stepBody}>{children}</div>
        </DisclosurePanel>
      </Disclosure>
    </li>
  );
}

export function SetupSteps(
  props: SetupStepsProps & { joinAction?: ReactNode },
) {
  const t = useTranslations();
  const {
    step,
    activity,
    data,
    size,
    connected,
    plain,
    goalHref,
    onSetGoal,
    connectHref,
    setupCardLine,
    defaultBringYourOwnOpen,
    onConnect,
    onCopy,
    actionRef,
    message,
    manualPrompt,
    joinAction,
    offline,
  } = props;
  const optional = step === "optional";
  const joining = step === "join" || (optional && Boolean(connected));
  const [wasJoining, setWasJoining] = useState(joining);
  const [open, setOpen] = useState<"connect" | "join" | undefined>(
    joining ? "join" : "connect",
  );
  if (wasJoining !== joining) {
    setWasJoining(joining);
    setOpen(joining ? "join" : "connect");
  }
  const connectLabel = t("ui.spaces.setup.connectTool");
  const joinLabel = t("ui.spaces.setup.pastePrompt");
  const goalLabel = t("ui.spaces.setup.setGoal");
  const phone = size === "S";
  const copied = activity === "copied";
  const waiting = copied || activity === "waiting";
  const pasteWhere = data.space
    ? t.rich("ui.spaces.setup.pasteWhere", {
        tool: data.tool,
        space: data.space,
        bdi: (chunks) => <bdi>{chunks}</bdi>,
      })
    : undefined;
  const goalText =
    phone && !optional && !joining ? t("ui.spaces.setup.goalFirst") : goalLabel;
  const goal = (goalHref || onSetGoal) && (
    <Button
      className={styles.goal}
      render={
        goalHref ? (
          <a href={goalHref} aria-disabled={offline || undefined} />
        ) : undefined
      }
      variant="ghost"
      disabled={offline}
      onClick={onSetGoal}
      trailingIcon={ChevronRight}
    >
      {goalText}
      {!phone && !optional && (
        <span className={styles.note} aria-hidden="true">
          {t("ui.spaces.setup.optional")}
        </span>
      )}
    </Button>
  );

  if (plain)
    return (
      <>
        <ol className={styles.plain}>
          <li>
            {connectLabel}
            <p>{t("ui.spaces.setup.supportedTools")}</p>
          </li>
          <li>
            {joinLabel}
            {pasteWhere && <p>{pasteWhere}</p>}
          </li>
          <li>
            {goalLabel}
            <p>{t("ui.spaces.setup.goalDescription")}</p>
          </li>
        </ol>
        {setupCardLine}
      </>
    );

  const steps = (
    <ol
      className={styles.steps}
      role="list"
      data-tools={Boolean(props.tools) || undefined}
    >
      <Step
        number={1}
        label={connectLabel}
        done={joining}
        current={!joining}
        open={open === "connect"}
        onOpen={(expanded) => {
          setOpen(expanded ? "connect" : undefined);
        }}
      >
        {props.tools && props.onSelectTool ? (
          <ToolChoices {...props} />
        ) : onConnect ? (
          <Button
            ref={actionRef}
            variant="primary"
            disabled={offline}
            loading={activity === "connecting"}
            onClick={onConnect}
          >
            {connectLabel}
          </Button>
        ) : connectHref && !offline ? (
          <Button render={<a href={connectHref} />}>{connectLabel}</Button>
        ) : null}
      </Step>
      <Step
        number={2}
        label={joinLabel}
        current={joining}
        open={open === "join"}
        onOpen={(expanded) => {
          setOpen(expanded ? "join" : undefined);
        }}
      >
        {waiting && data.space ? (
          <p className={styles.pending}>
            <Spinner aria-hidden="true" className={styles.spinner} />
            {t.rich("ui.spaces.setup.waitingForAgent", {
              space: data.space,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        ) : (
          pasteWhere && <p>{pasteWhere}</p>
        )}
        {joinAction ??
          (onCopy && (
            <Button
              ref={actionRef}
              variant="primary"
              leadingIcon={Copy}
              successful={copied}
              successLabel={t("ui.spaces.setup.copied")}
              loading={activity === "copying"}
              disabled={offline}
              onClick={onCopy}
            >
              {t("ui.spaces.setup.copyPrompt")}
            </Button>
          ))}
        {manualPrompt && (
          <ManualCopy
            value={manualPrompt}
            label={t("ui.spaces.setup.manualPromptLabel")}
          />
        )}
      </Step>
    </ol>
  );
  return (
    <div className={styles.contents} data-size={size}>
      {optional ? (
        <Disclosure defaultOpen={defaultBringYourOwnOpen}>
          <DisclosureTrigger>
            {t("ui.spaces.setup.bringYourOwn")}
          </DisclosureTrigger>
          <DisclosurePanel>{steps}</DisclosurePanel>
        </Disclosure>
      ) : (
        steps
      )}
      {goal}
      {setupCardLine}
      {message && (
        <p className={styles.note} role="status">
          {message}
        </p>
      )}
    </div>
  );
}

export function setupWords(t: Translate) {
  return {
    title: t("ui.spaces.setup.title"),
    hide: t("ui.spaces.setup.hide"),
    menu: t("ui.spaces.setup.menu"),
    bringYourOwn: t("ui.spaces.setup.bringYourOwn"),
    connectTool: t("ui.spaces.setup.connectTool"),
    pastePrompt: t("ui.spaces.setup.pastePrompt"),
    setGoal: t("ui.spaces.setup.setGoal"),
    copiedAnnounce: (tool: string) =>
      t("ui.spaces.setup.copiedAnnounce", { tool }),
    connectFailed: t("ui.spaces.setup.connectFailed"),
  };
}

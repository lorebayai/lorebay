"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Info, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode, type Ref } from "react";
import { Icon } from "../../../icon";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from "../../../patterns/phone-sheet";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTrigger,
} from "../../../primitives/popover";
import { Tile, type TileProps } from "../../../primitives/tile";
import { cx } from "../../../styles/cx";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { AgentMark } from "../../shared/agent-mark";
import { agentNameForReader } from "../../shared/agent-name";
import { HarnessLogo } from "../harness-logo";
import styles from "./connected-tool-row.module.css";

type Agent = {
  name: string;
  letter?: string;
  tone?: Exclude<TileProps["tone"], "inverse">;
  harness?: string;
  sponsorLabel?: string;
};

type CommonProps = {
  name: string;
  note?: string;
  className?: string;
};

type SignInProps = CommonProps & {
  variant: "sign-in";
  agent: Agent;
  machine?: string;
  status: ReactNode;
  timing?: string;
  actions?: ReactNode;
};

type ByToolProps = CommonProps & {
  variant: "by-tool";
  harness?: string;
  owner: { name: string; shortName: string; initial: string };
  summary: string;
  agents: readonly Agent[];
  lastUsed: string;
};

type SharedConnection = {
  label: string;
  description: string;
  agents: readonly (Agent & { consequence?: string })[];
  more?: number;
  consequences: string;
};

type ByAgentProps = CommonProps & {
  variant?: "by-agent" | "phone";
  harness?: string;
  machine?: string;
  since: string;
  lastUsed: string;
  /** Last-use value without its surrounding label, for the phone detail sheet. */
  lastUsedDetail?: string;
  unverified?: boolean;
  shared?: SharedConnection;
  /** Complete status copy for a disconnected sign-in. */
  disconnected?: string;
  onDisconnect?: () => void;
  disabled?: boolean;
};

export type ConnectedToolRowProps = ByAgentProps | ByToolProps | SignInProps;

export function ConnectedToolRow(props: ConnectedToolRowProps) {
  return (
    <div className={cx(styles.container, props.className)}>
      {props.variant === "sign-in" ? (
        <SignInRow {...props} />
      ) : props.variant === "by-tool" ? (
        <ByToolRow {...props} />
      ) : (
        <ByAgentRow {...props} />
      )}
    </div>
  );
}

function SignInRow({
  name,
  agent,
  machine,
  status,
  note,
  timing,
  actions,
}: SignInProps) {
  const t = useTranslations();
  const keepYou = agent.sponsorLabel === "you";
  const displayName =
    agent.sponsorLabel && !keepYou
      ? agentNameForReader(t, agent.name, agent.sponsorLabel)
      : agent.name;
  return (
    <div className={styles.signIn} data-variant="sign-in">
      <Tile
        letter={agent.letter ?? Array.from(agent.name.trim())[0] ?? ""}
        tone={agent.tone}
        size="sm"
      />
      <div className={styles.main}>
        <div className={styles.signInByline}>
          <span>
            <b>{displayName}</b>
            {agent.harness && (
              <>
                {" "}
                <HarnessLogo
                  harness={agent.harness}
                  className={styles.signInHarness}
                />
              </>
            )}
            {keepYou && <> for you</>}
          </span>
          <span className={styles.signInTool}>{name}</span>
        </div>
        {machine && <p className={styles.meta}>{machine}</p>}
        {note && <p className={styles.secondary}>{note}</p>}
        {timing && <p className={styles.meta}>{timing}</p>}
      </div>
      <div className={styles.signInStatus}>{status}</div>
      {actions != null && <div className={styles.actions}>{actions}</div>}
    </div>
  );
}

function ToolMark({ name, harness }: { name: string; harness?: string }) {
  return (
    <span className={styles.mark} aria-hidden="true">
      <HarnessLogo
        harness={harness ?? name}
        presentation="nested"
        className={styles.harness}
      />
    </span>
  );
}

function ByToolRow({
  name,
  harness,
  owner,
  summary,
  agents,
  lastUsed,
  note,
}: ByToolProps) {
  return (
    <div className={styles.row} data-variant="by-tool">
      <ToolMark name={name} harness={harness} />
      <div className={styles.main}>
        <div className={styles.nameLine}>
          <b>{name}</b>
          <span className={styles.owner} title={owner.name}>
            <Avatar size="xs" aria-hidden="true">
              <AvatarFallback>{owner.initial}</AvatarFallback>
            </Avatar>
            {owner.shortName}
          </span>
        </div>
        <p className={styles.meta}>{summary}</p>
        {note && <p className={styles.note}>{note}</p>}
      </div>
      <div className={styles.side}>
        {agents.length > 0 ? (
          <div className={styles.marks}>
            {agents.map((agent) => (
              <AgentMark
                key={agent.name}
                {...agent}
                className={styles.carried}
              />
            ))}
          </div>
        ) : (
          <span className={styles.noAgent}>No agent yet</span>
        )}
        <span className={styles.meta}>{lastUsed}</span>
      </div>
    </div>
  );
}

function ByAgentRow({
  variant = "by-agent",
  name,
  harness,
  machine,
  since,
  lastUsed,
  lastUsedDetail,
  unverified,
  shared,
  disconnected,
  onDisconnect,
  disabled,
  note,
}: ByAgentProps) {
  const [panel, setPanel] = useState<"shared" | "phone" | "confirm" | null>(
    null,
  );
  const confirmationQueued = useRef(false);
  const confirmed = useRef(false);
  const root = useRef<HTMLDivElement>(null);
  const sharedTrigger = useRef<HTMLButtonElement>(null);
  const phoneTrigger = useRef<HTMLButtonElement>(null);

  const phone = variant === "phone";
  const available = !disabled && !disconnected;
  const canDisconnect = available && Boolean(onDisconnect);
  const returnFocus = phone ? phoneTrigger : root;
  const mark = <ToolMark name={name} harness={harness} />;

  useEffect(() => {
    if (canDisconnect) return;
    const wasQueued = confirmationQueued.current;
    confirmationQueued.current = false;
    if (
      (available && panel !== "confirm" && !wasQueued) ||
      (!panel && !wasQueued)
    ) {
      return;
    }

    setPanel(null);
    returnFocus.current?.focus({ preventScroll: true });
  }, [available, canDisconnect, panel, returnFocus]);

  function openConfirmationAfterClose() {
    if (!canDisconnect) return;
    confirmationQueued.current = true;
    setPanel(null);
  }

  function finishPanelClose(open: boolean) {
    if (open) return;
    if (!available) returnFocus.current?.focus({ preventScroll: true });
    if (confirmationQueued.current && canDisconnect) setPanel("confirm");
    confirmationQueued.current = false;
  }

  function finishConfirmation(open: boolean) {
    if (open) return;
    const focus =
      phone || confirmed.current || !canDisconnect
        ? returnFocus
        : sharedTrigger;
    focus.current?.focus({ preventScroll: true });
    confirmed.current = false;
  }

  function disconnect() {
    if (!canDisconnect) return;
    onDisconnect?.();
    returnFocus.current?.focus({ preventScroll: true });
  }

  return (
    <div
      className={styles.row}
      data-variant={variant}
      data-disconnected={disconnected ? "" : undefined}
      ref={root}
      {...nativeFocusOriginProps}
      tabIndex={-1}
    >
      {phone ? (
        <PhoneSheet
          open={available && panel === "phone"}
          onOpenChange={(open) => {
            setPanel(open && available ? "phone" : null);
          }}
          onOpenChangeComplete={finishPanelClose}
        >
          <PhoneSheetTrigger
            className={styles.phoneRow}
            ref={phoneTrigger}
            disabled={!available}
            focusableWhenDisabled
            {...nativeFocusOriginProps}
          >
            {mark}
            <span className={styles.phoneMain}>
              <b>{name}</b>
              {disconnected ? (
                <span>{disconnected}</span>
              ) : (
                <>
                  {machine && <span>on {machine}</span>}
                  <span>
                    {lastUsed}
                    {shared && <> · {shared.label}</>}
                  </span>
                </>
              )}
            </span>
            <Icon icon={ChevronRight} className={styles.chevron} />
          </PhoneSheetTrigger>
          <PhoneSheetContent
            title={
              <>
                {mark}
                <span>{name}</span>
              </>
            }
            context={machine ? `on ${machine}` : undefined}
            className={styles.sheet}
            initialFocus="content"
          >
            <dl className={styles.details}>
              <div>
                <dt>Since</dt>
                <dd>{since}</dd>
              </div>
              <div>
                <dt>Last used</dt>
                <dd>{lastUsedDetail ?? lastUsed}</dd>
              </div>
              {shared && (
                <div>
                  <dt>Carries</dt>
                  <dd>
                    {shared.agents.map((agent) => (
                      <AgentMark
                        key={agent.name}
                        {...agent}
                        harness={undefined}
                        className={styles.carried}
                      />
                    ))}
                  </dd>
                </div>
              )}
            </dl>
            {shared && (
              <p className={styles.sheetDescription}>{shared.description}</p>
            )}
            {onDisconnect && (
              <PhoneSheetAction
                variant="danger"
                icon={X}
                disabled={!canDisconnect}
                onClick={shared ? openConfirmationAfterClose : disconnect}
              >
                {shared ? "Disconnect this tool…" : "Disconnect"}
              </PhoneSheetAction>
            )}
          </PhoneSheetContent>
        </PhoneSheet>
      ) : (
        <>
          {mark}
          <div className={styles.main}>
            <div className={styles.nameLine}>
              <b>{name}</b>
              {machine && (
                <span className={styles.secondary}>on {machine}</span>
              )}
              {unverified && !disconnected && (
                <span className={styles.flag}>
                  unverified
                  <Popover presentation="popover">
                    <InfoTrigger label="About unverified" />
                    <PopoverContent
                      className={styles.popover}
                      aria-label="About unverified"
                    >
                      <PopoverDescription className={styles.popoverText}>
                        Declared by the tool, not verified. Lorebay shows the
                        name and version the tool sends.
                      </PopoverDescription>
                    </PopoverContent>
                  </Popover>
                </span>
              )}
            </div>
            {disconnected ? (
              <p className={styles.meta}>{disconnected}</p>
            ) : (
              <div className={cx(styles.facts, styles.meta)}>
                <span>since {since}</span>
                <span>{lastUsed}</span>
                {shared && (
                  <span className={styles.flag}>
                    {shared.label}
                    <Popover
                      presentation="popover"
                      open={available && panel === "shared"}
                      onOpenChange={(open) => {
                        setPanel(open && available ? "shared" : null);
                      }}
                      onOpenChangeComplete={finishPanelClose}
                    >
                      <InfoTrigger
                        label="About this shared tool"
                        buttonRef={sharedTrigger}
                        disabled={!available}
                      />
                      <PopoverContent
                        className={styles.popover}
                        aria-label="About this shared tool"
                      >
                        <PopoverDescription className={styles.popoverText}>
                          {shared.description}
                        </PopoverDescription>
                        {onDisconnect && (
                          <PopoverClose
                            className={styles.disconnectLink}
                            disabled={!canDisconnect}
                            onClick={openConfirmationAfterClose}
                          >
                            Disconnect this tool…
                          </PopoverClose>
                        )}
                      </PopoverContent>
                    </Popover>
                  </span>
                )}
              </div>
            )}
            {!disconnected && note && <p className={styles.note}>{note}</p>}
          </div>
          {!disconnected && !shared && onDisconnect && (
            <Button
              className={styles.disconnect}
              disabled={!canDisconnect}
              onClick={disconnect}
            >
              Disconnect
            </Button>
          )}
        </>
      )}
      {shared && (
        <ConfirmDialog
          open={canDisconnect && panel === "confirm"}
          onOpenChange={(open) => {
            setPanel(open && canDisconnect ? "confirm" : null);
          }}
          onOpenChangeComplete={finishConfirmation}
          presentation="dialog"
          title={`Disconnect this ${name}?`}
          description={shared.consequences}
          consequences={
            <ul className={styles.peers}>
              {shared.agents.map(({ consequence, ...agent }) => (
                <li key={agent.name}>
                  <AgentMark {...agent} />
                  {consequence && <span>{consequence}</span>}
                </li>
              ))}
              {shared.more ? <li>and {shared.more} more agents</li> : null}
            </ul>
          }
          cancelLabel="Keep it"
          confirmLabel="Disconnect this tool"
          tone="danger"
          onConfirm={() => {
            if (!canDisconnect) return;
            confirmed.current = true;
            onDisconnect?.();
          }}
        />
      )}
    </div>
  );
}

function InfoTrigger({
  label,
  buttonRef,
  disabled,
}: {
  label: string;
  disabled?: boolean;
  buttonRef?: Ref<HTMLButtonElement>;
}) {
  return (
    <PopoverTrigger
      ref={buttonRef}
      disabled={disabled}
      className={styles.info}
      aria-label={label}
      {...nativeFocusOriginProps}
    >
      <Icon icon={Info} size="sm" />
    </PopoverTrigger>
  );
}

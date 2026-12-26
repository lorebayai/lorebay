import { useTranslations } from "#translator";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Spinner } from "../../../primitives/spinner";
import { StateChip, type StateChipTone } from "../../../primitives/state-chip";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import { ConnectedToolRow } from "../../agents/connected-tool-row";
import type {
  ConnectedToolRecord,
  ConnectedToolState,
} from "./connected-tools-model";
import styles from "./connected-tools.module.css";

const stateMeta = {
  "needs-sign-in": ["ui.agents.connectedTools.stateNeedsSignIn", "risk"],
  "waiting-ok": ["ui.agents.connectedTools.stateWaitingOk", "info"],
  unused: ["ui.agents.connectedTools.stateUnused", "neutral"],
  disconnected: ["ui.agents.connectedTools.stateDisconnected", "neutral"],
  live: ["ui.agents.connectedTools.stateLive", "on"],
} as const satisfies Record<
  ConnectedToolState,
  readonly [string, StateChipTone]
>;

export function SignIn({
  id,
  record,
  compact,
  full,
  pending,
  error,
  onReconnect,
  onDisconnect,
  onFocusRow,
}: {
  id: string;
  record: ConnectedToolRecord;
  compact: boolean;
  full: boolean;
  pending: boolean;
  error?: string;
  onReconnect?: () => void;
  onDisconnect?: (keyboard: boolean) => void;
  onFocusRow: () => void;
}) {
  const t = useTranslations();
  const { agent, name, machine, status, note, firstUsed, lastUsed } = record;
  const [defaultLabelKey, tone] = stateMeta[status.state];
  const timing =
    full &&
    (firstUsed && lastUsed
      ? t("ui.agents.connectedTools.firstAndLastUsed", {
          first: firstUsed,
          last: lastUsed,
        })
      : firstUsed
        ? t("ui.agents.connectedTools.firstUsed", { date: firstUsed })
        : lastUsed
          ? t("ui.agents.connectedTools.lastUsed", { date: lastUsed })
          : "");
  const who = machine
    ? t("ui.agents.connectedTools.whoOnMachine", {
        agent: `\u2068${agent.name}\u2069`,
        tool: `\u2068${name}\u2069`,
        machine: `\u2068${machine}\u2069`,
      })
    : t("ui.agents.connectedTools.who", {
        agent: `\u2068${agent.name}\u2069`,
        tool: `\u2068${name}\u2069`,
      });
  const approver = status.state === "waiting-ok" ? status.approver : undefined;

  return (
    <li
      id={id}
      className={styles.row}
      tabIndex={-1}
      {...nativeFocusOriginProps}
      onFocusCapture={(event) => {
        nativeFocusOriginProps.onFocusCapture?.(event);
        onFocusRow();
      }}
    >
      <ConnectedToolRow
        variant="sign-in"
        className={styles.signIn}
        agent={agent}
        name={name}
        machine={machine}
        note={compact ? undefined : note}
        timing={timing || undefined}
        status={
          <StateChip
            className={styles.chip}
            tone={tone}
            leading={
              approver && (
                <Avatar
                  className={styles.approver}
                  size="xs"
                  aria-hidden="true"
                >
                  <AvatarFallback>{approver.initial}</AvatarFallback>
                </Avatar>
              )
            }
          >
            {status.label ??
              (approver ? (
                <span>
                  {t.rich("ui.agents.connectedTools.waitingForApprover", {
                    name: approver.name,
                    v: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </span>
              ) : (
                t(defaultLabelKey)
              ))}
          </StateChip>
        }
        actions={
          pending ? (
            <span className={styles.pending}>
              <Spinner />
              {t("ui.agents.connectedTools.reconnecting")}
            </span>
          ) : (
            (onReconnect || onDisconnect) && (
              <>
                {onReconnect && (
                  <Button
                    size="sm"
                    variant="primary"
                    aria-label={t("ui.agents.connectedTools.reconnectAria", {
                      who,
                    })}
                    data-connection-action="reconnect"
                    onClick={onReconnect}
                  >
                    {t("ui.agents.connectedTools.reconnect")}
                  </Button>
                )}
                {onDisconnect && (
                  <Button
                    size="sm"
                    aria-label={t("ui.agents.connectedTools.disconnectAria", {
                      who,
                    })}
                    data-connection-action="disconnect"
                    onClick={(event) => {
                      onDisconnect(event.detail === 0);
                    }}
                  >
                    {t("ui.agents.connectedTools.disconnect")}
                  </Button>
                )}
              </>
            )
          )
        }
      />
      {error && (
        <p className={styles.error} role="alert">
          {error}
        </p>
      )}
    </li>
  );
}

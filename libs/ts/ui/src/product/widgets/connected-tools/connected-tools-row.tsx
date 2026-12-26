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

const labelMeta = {
  "needs-sign-in": ["ui.agents.connectionNote.needsSignIn", "risk"],
  "waiting-ok": ["ui.agents.connectionNote.waiting", "info"],
  unused: ["ui.agents.connectedTools.stateUnused", "neutral"],
  disconnected: ["ui.agents.connectionNote.disconnected", "neutral"],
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
  const [defaultLabelKey, tone] = labelMeta[status.state];
  const timing = full
    ? firstUsed && lastUsed
      ? t("ui.agents.connectedTools.usedBoth", {
          first: firstUsed,
          last: lastUsed,
        })
      : firstUsed
        ? t("ui.agents.connectedTools.firstUsed", { date: firstUsed })
        : lastUsed
          ? t("ui.agents.connectedTools.lastUsed", { date: lastUsed })
          : ""
    : "";
  const actionValues = {
    hasMachine: machine ? "yes" : "no",
    agent: `\u2068${agent.name}\u2069`,
    tool: `\u2068${name}\u2069`,
    machine: machine ? `\u2068${machine}\u2069` : "",
  } as const;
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
              (approver
                ? t.rich("ui.agents.connectedTools.waitingForApprover", {
                    name: approver.name,
                    bdi: (chunks) => <bdi>{chunks}</bdi>,
                  })
                : t(defaultLabelKey))}
          </StateChip>
        }
        actions={
          pending ? (
            <span className={styles.pending}>
              <Spinner />
              <span>{t("ui.agents.connectedTools.reconnecting")}</span>
            </span>
          ) : (
            (onReconnect || onDisconnect) && (
              <>
                {onReconnect && (
                  <Button
                    size="sm"
                    variant="primary"
                    aria-label={t(
                      "ui.agents.connectedTools.reconnectLabel",
                      actionValues,
                    )}
                    data-connection-action="reconnect"
                    onClick={onReconnect}
                  >
                    {t("ui.agents.connectedTools.reconnect")}
                  </Button>
                )}
                {onDisconnect && (
                  <Button
                    size="sm"
                    aria-label={t(
                      "ui.agents.connectedTools.disconnectLabel",
                      actionValues,
                    )}
                    data-connection-action="disconnect"
                    onClick={(event) => {
                      onDisconnect(event.detail === 0);
                    }}
                  >
                    {t("ui.agents.connectedToolRow.disconnect")}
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

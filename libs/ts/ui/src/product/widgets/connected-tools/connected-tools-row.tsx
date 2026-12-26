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

const labels: Record<ConnectedToolState, [string, StateChipTone]> = {
  "needs-sign-in": ["Needs sign-in", "risk"],
  "waiting-ok": ["Waiting for an OK", "info"],
  unused: ["Unused", "neutral"],
  disconnected: ["Disconnected", "neutral"],
  live: ["In use", "on"],
};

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
  const { agent, name, machine, status, note, firstUsed, lastUsed } = record;
  const [defaultLabel, tone] = labels[status.state];
  const timing =
    full &&
    [firstUsed && `First used ${firstUsed}`, lastUsed && `last ${lastUsed}`]
      .filter(Boolean)
      .join(" · ");
  const who = `${agent.name}'s ${name}${machine ? ` on ${machine}` : ""}`;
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
              (approver ? `Waiting for ${approver.name}'s OK` : defaultLabel)}
          </StateChip>
        }
        actions={
          pending ? (
            <span className={styles.pending}>
              <Spinner />
              Reconnecting
            </span>
          ) : (
            (onReconnect || onDisconnect) && (
              <>
                {onReconnect && (
                  <Button
                    size="sm"
                    variant="primary"
                    aria-label={`Reconnect ${who}`}
                    data-connection-action="reconnect"
                    onClick={onReconnect}
                  >
                    Reconnect
                  </Button>
                )}
                {onDisconnect && (
                  <Button
                    size="sm"
                    aria-label={`Disconnect ${who}`}
                    data-connection-action="disconnect"
                    onClick={(event) => {
                      onDisconnect(event.detail === 0);
                    }}
                  >
                    Disconnect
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

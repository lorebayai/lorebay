import type { ConnectedToolRowProps } from "../../agents/connected-tool-row";

type SignInRow = Extract<ConnectedToolRowProps, { variant: "sign-in" }>;

const signInStates = [
  "needs-sign-in",
  "waiting-ok",
  "unused",
  "disconnected",
  "live",
] as const;

export type ConnectedToolState = (typeof signInStates)[number];

export type ConnectedToolStatus = {
  state: ConnectedToolState;
  label?: string;
  approver?: { name: string; initial: string };
};

export type ConnectedToolResult = {
  status: ConnectedToolStatus;
  note?: string;
  firstUsed?: string;
  lastUsed?: string;
};

export type ConnectedToolRecord = Pick<SignInRow, "name" | "machine"> &
  ConnectedToolResult & {
    /** A unique sign-in ID that survives scope, order and data refreshes. */
    id: string;
    agent: SignInRow["agent"] & { id: string };
    spaceIds: readonly string[];
    permissions?: { reconnect?: boolean; disconnect?: boolean };
  };

export type ConnectedToolsOrder = "state" | "agent" | "tool";

export const orderOptions = [
  { value: "state", label: "Needs sign-in first" },
  { value: "agent", label: "By agent" },
  { value: "tool", label: "By tool" },
] as const;

export function sameStatus(a: ConnectedToolStatus, b: ConnectedToolStatus) {
  return (
    a.state === b.state &&
    a.label === b.label &&
    a.approver?.name === b.approver?.name &&
    a.approver?.initial === b.approver?.initial
  );
}

export function sortSignIns(
  a: ConnectedToolRecord,
  b: ConnectedToolRecord,
  order: ConnectedToolsOrder,
  compare: (first: string, second: string) => number,
) {
  const by =
    order === "agent"
      ? compare(a.agent.name, b.agent.name)
      : order === "tool"
        ? compare(a.name, b.name)
        : 0;
  return (
    by ||
    signInStates.indexOf(a.status.state) - signInStates.indexOf(b.status.state)
  );
}

export function isDisconnectable(state: ConnectedToolState) {
  return (
    state === "needs-sign-in" || state === "waiting-ok" || state === "unused"
  );
}

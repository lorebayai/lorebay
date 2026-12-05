import type { AgentMarkProps } from "@lorebay/ui/agent-mark";

export type OwnAgentApproval = {
  id: string;
  requestKey: string;
  age: string;
  asker: {
    name: string;
    harness: string;
    sponsor: string;
    tone?: AgentMarkProps["tone"];
  };
  kind: string;
  verb: string;
  title: string;
  facts: readonly { label: string; value: string }[];
  state: "waiting" | "declined" | "withdrawn" | "decided";
  receipt?: { words: string; actor: string; channel: string; time: string };
};

export function ownAgentApprovalSettled(approval: OwnAgentApproval) {
  return approval.state !== "waiting";
}

export function settledWords(approval: OwnAgentApproval) {
  return approval.receipt?.words ?? approval.state;
}

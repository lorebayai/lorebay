import { scenarioPeople } from "./scenario-cast";
import { agent, person } from "./world";

function personCandidate(id: string) {
  const match = person(id);
  if (!match) throw new Error("The picker requires a shared sample person.");
  return { kind: "person", id: match.id, name: match.name } as const;
}

function agentCandidate(id: string) {
  const match = agent(id);
  if (!match) throw new Error("The picker requires a shared sample agent.");
  return {
    kind: "agent",
    id: match.id,
    name: match.name,
    harness: match.harness,
  } as const;
}

const invited = {
  kind: "person",
  ...scenarioPeople.remy,
  invited: true,
} as const;
const longInvited = {
  kind: "person",
  id: "maria-fernanda-setup",
  name: "maria.fernanda.oliveira-castellanos+regional-operations@rowanfield.example",
  invited: true,
} as const;
const maximiliana = { kind: "person", ...scenarioPeople.maximiliana } as const;
const maria = { kind: "person", ...scenarioPeople.maria } as const;
const noor = { kind: "person", ...scenarioPeople.noor } as const;
const international = [
  { kind: "person", id: "sakura", name: "渡辺 さくら" },
  { kind: "person", id: "jo", name: "Jo Li" },
  { kind: "person", id: "kofi", name: "Kofi Mensah" },
  { kind: "person", id: "ana-reyes", name: "Ana Reyes" },
] as const;
const scout = agentCandidate("scout");
const opsAgents = [scout, agentCandidate("quill")];
const payables = {
  kind: "agent",
  id: "payables-reconciler",
  name: "Payables Reconciler",
  harness: "claude-code",
} as const;

export const pickerSamples = {
  owner: [
    personCandidate("dana"),
    personCandidate("elena"),
    personCandidate("miles"),
    personCandidate("priya"),
    personCandidate("alex"),
    invited,
  ],
  ownerWorst: [
    maximiliana,
    personCandidate("elena"),
    ...international,
    personCandidate("miles"),
    personCandidate("priya"),
    personCandidate("alex"),
    noor,
    longInvited,
  ],
  ops: [
    personCandidate("dana"),
    personCandidate("priya"),
    personCandidate("alex"),
    noor,
    ...opsAgents,
  ],
  opsWorstSelection: [maximiliana.id, scout.id],
  opsWorst: [
    maximiliana,
    international[0],
    personCandidate("alex"),
    maria,
    ...opsAgents,
    payables,
  ],
};

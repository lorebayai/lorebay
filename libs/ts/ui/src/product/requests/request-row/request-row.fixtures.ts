import { agent, space, world } from "../../story-data/world";
import type { AnswerOption } from "../answer-options";
import type { RequestKind } from "../request-chip";
import type { RequestRowAsker, RequestRowData } from "./request-row";

type RecordData = {
  id: string;
  kind: RequestKind;
  q: string;
  space: string;
  age: string;
  agent?: string;
  blocking?: boolean;
  fig?: string;
  meanwhile?: string;
  options?: readonly string[];
  who?: string;
  why?: string;
  fallback?: string;
};

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } satisfies Record<
  number,
  RequestRowAsker["tone"]
>;

const targets: Record<string, readonly [string, string]> = {
  r1: ["G-6", "Vendor payments"],
  r2: ["T-41", "Refunds batch 3"],
  r3: ["T-44", "Merge discount rules"],
  r4: ["G-1", "Crew launch"],
  r5: ["G-6", "Vendor payments"],
  r6: ["G-4", "Crew pricing page"],
  r8: ["G-3", "Customer interview round"],
  o4: ["G-4", "Crew pricing page"],
};

const records: readonly RecordData[] = [
  ...world.requests,
  ...world.waitingOnOthers,
  ...world.askedByElena,
];

export type StoryRequest = {
  id: string;
  data: RequestRowData;
  options: readonly string[];
  who?: string;
  why?: string;
  fallback?: string;
};

export const ownAnswer = "Write another answer";

export function storyRequest(id: string): StoryRequest {
  const record = records.find((item) => item.id === id);
  if (!record)
    throw new Error(
      "A request row needs its shared question before it can show the decision.",
    );
  const knownAgent = record.agent ? agent(record.agent) : undefined;
  const target = targets[id];
  const targetArea = target?.[0].startsWith("G-") ? "goals" : "tasks";
  return {
    id,
    data: {
      kind: record.kind,
      question: record.q,
      space: space(record.space)?.name ?? record.space,
      age: record.age,
      blocking: record.blocking,
      figure: record.fig || undefined,
      meanwhile: record.meanwhile,
      asker: knownAgent && {
        name: knownAgent.name,
        tone: tones[knownAgent.tint],
        harness: knownAgent.harness,
        forName:
          knownAgent.sponsor === world.me.name
            ? "you"
            : knownAgent.sponsor.split(" ")[0],
      },
      target: target && {
        objectKey: target[0],
        title: target[1],
        href: `/${world.org.slug}/${record.space}/${targetArea}/${target[0]}`,
      },
    },
    options: record.options ?? [],
    who: record.who,
    why: record.why,
    fallback: record.fallback,
  };
}

export const worstQuestion: StoryRequest = {
  id: "reconciliation",
  data: {
    kind: "Question",
    question:
      "Before I send the October payout run, should I pay Überweisung an Müller GmbH the full $1,240,000.00? Their invoice is $3,180.00 above the purchase order, and their bank details changed on Nov 18. If you would rather wait, I can hold this one vendor, pay the other 41 today, then ask again on Monday.",
    asker: { name: "Reconciliation helper for EMEA", tone: "tint-1" },
    space: "Ops & support",
    age: "4 h",
    figure: "$1,240,000.00",
    blocking: true,
  },
  options: [
    "Pay $1,240,000.00 in full",
    "Hold Überweisung an Müller GmbH",
    "請求書の確認",
    ownAnswer,
  ],
};

export function answerOptionsFor(request: StoryRequest): AnswerOption[] {
  return request.options.map((label) => ({
    id: label,
    label,
    ...(label === ownAnswer ? { own: true as const } : {}),
  }));
}

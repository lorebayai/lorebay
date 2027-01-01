import type {
  FilePreviewContent,
  FilePreviewProps,
} from "../files/file-preview";
import { agent, person, space, world } from "./world";

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const goal = world.requests.find(({ id }) => id === "r4");
const payment = world.requests.find(({ id }) => id === "r1");
const interview = world.requests.find(({ id }) => id === "r8");
const invoice = world.files.find(({ id }) => id === "tidewater-invoice");
const policy = world.files.find(({ id }) => id === "refund-policy");
const priya = person("priya");
const jordan = person("jordan");
const approver = person("elena");

if (
  !goal?.change ||
  !payment?.payment ||
  !interview ||
  !invoice ||
  !policy ||
  !priya ||
  !jordan ||
  !approver
)
  throw new Error(
    "The decision stories need the launch, supplier invoice and members.",
  );

const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

function asker(name: string, place?: string) {
  const record = agent(name);
  return {
    name,
    harness: record?.harness,
    tone: record && tones[record.tint],
    space: place,
  };
}

export const storyDecision = {
  goal: {
    id: goal.id,
    asker: asker(goal.agent, space(goal.space)?.name),
    title: `Move “${goal.goal}” to ${goal.change.due[1] ?? ""}?`,
    from: goal.change.due[0] ?? "",
    to: goal.change.due[1] ?? "",
    fromState: "At risk, 5 days to go",
    toState: "At risk, 7 days to go",
    reason: goal.why,
  },
  payment: {
    title: payment.q,
    asker: asker(payment.agent, space(payment.space)?.name),
    sum: dollars.format(payment.payment.amount),
    purpose: "2,000 printed leaflets",
    effect: `After you approve, ${payment.agent} can pay. Lorebay itself pays nothing.`,
  },
  agentQuestion: {
    title: interview.q,
    asker: interview.agent,
  },
  file: {
    title: "Share the refund policy?",
    asker: asker(policy.by, space(policy.space)?.name),
    detail: "Anyone with the link can open the file.",
    name: policy.name,
  },
  recorded: {
    title: "Did you say this?",
    quote: "The launch mail looks great.",
    attribution: "Your words",
  },
  removal: {
    person: priya,
    approver,
    frequencyNote: "Asked at most once an hour",
    taker: jordan,
    asker: asker(policy.by, world.org.name),
    losses: [
      {
        id: "tasks",
        count: 2,
        tone: "loss",
        text: "tasks canceled",
        sentence: "2 tasks canceled.",
      },
      {
        id: "private",
        count: 1,
        tone: "loss",
        text: "private space closed",
        sentence: "1 private space closed.",
      },
      {
        id: "requests",
        count: 1,
        tone: "loss",
        text: "request withdrawn",
        sentence: "1 request withdrawn.",
      },
    ],
    takeover: [
      {
        id: jordan.id,
        text: `${jordan.name} takes over 1 goal and 1 request.`,
      },
    ],
    refused: "That password didn’t match. Try again.",
  },
} as const;

export const storyDecisionFiles = {
  policy: {
    file: {
      ...policy,
      title: "Refund policy",
      kindLabel: policy.kind,
      version: "2",
      source: { kind: "person", name: policy.by, age: policy.age },
    },
    content: {
      kind: "markdown",
      markdown: `# Refund policy

Refunds over $500 need approval from a team lead. Record the approved amount with the order before sending it.

## Full refunds

Give a full refund if the order arrives damaged or fails to arrive.

## Partial refunds

When one item is wrong, refund that item and keep the rest of the order.`,
    },
  },
  invoice: {
    file: {
      ...invoice,
      title: "Print contract",
      kindLabel: invoice.kind,
      version: "1",
      source: { kind: "person", name: invoice.by, age: invoice.age },
    },
    content: {
      kind: "pdf",
      pages: [
        {
          heading: "Print contract",
          organization: `${world.org.name} and ${payment.payment.payee}`,
          blocks: [
            {
              id: "work",
              kind: "text",
              text: "2,000 printed leaflets, delivered by December 8.",
            },
            {
              id: "price",
              kind: "text",
              text: `${dollars.format(payment.payment.amount)}, payable within 14 days.`,
            },
          ],
        },
      ],
    },
  },
} satisfies Record<
  string,
  { file: FilePreviewProps["file"]; content: FilePreviewContent }
>;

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
    purpose: "once, for 2,000 leaflets",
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

const printContract = {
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
      pages: [printContract],
    },
  },
} satisfies Record<
  string,
  { file: FilePreviewProps["file"]; content: FilePreviewContent }
>;

export const storyLongDecisionFiles = {
  markdown: {
    ...storyDecisionFiles.policy,
    content: {
      kind: "markdown",
      markdown: `${storyDecisionFiles.policy.content.markdown}

## Check the order

Open the original order. Check the item, the delivery date and the amount
the customer paid. Ask for the order number if the request arrived by email.

## Returns received at the warehouse

Wait for the warehouse to mark the item as received. If the customer has
proof of delivery, ask the warehouse to confirm it before deciding.

## Delivery charges

Refund the delivery charge when the whole order was damaged or lost. If
one item was wrong, refund that item and any charge to return it.

## Send the decision

Tell the customer which items the refund covers and the amount going back
to the original payment method. Give the date they should see it.

## Keep the record

Attach the receipt to the order. Record who checked the evidence and keep
the warehouse confirmation with the receipt.

## Follow up

Check again if the money has not appeared by the stated date. Give the
customer the refund reference so they can find it with their bank.

## Close the request

Mark the request complete once the receipt is attached and the customer
has the reference.`,
    },
  },
  pdf: {
    ...storyDecisionFiles.invoice,
    content: {
      kind: "pdf",
      pages: [
        {
          ...printContract,
          blocks: [
            ...printContract.blocks,
            {
              id: "paper",
              kind: "text",
              text: "Print both sides on 170 gsm matte paper. Use the approved two-color artwork and trim it to A5.",
            },
            {
              id: "approve-proof",
              kind: "text",
              text: "Send a printed proof to the buyer before the full run. The buyer will confirm artwork and quantities by November 30.",
            },
            {
              id: "packing",
              kind: "text",
              text: "Pack the leaflets in marked bundles of 100. Include one sample and the proof with the first carton.",
            },
            {
              id: "delivery",
              kind: "text",
              text: "Deliver to the receiving desk by 3 p.m. on December 8. Ask the receiving team to sign for the number of cartons.",
            },
            {
              id: "record",
              kind: "text",
              text: "Send the signed receipt with the invoice. The buyer will check the receipt against the original order before paying.",
            },
          ],
        },
        {
          heading: "Proof and delivery",
          blocks: [
            {
              id: "proof",
              kind: "text",
              text: "Approve a printed proof before the full run. Keep the signed proof with the delivery receipt.",
            },
          ],
        },
        {
          heading: "Payment and corrections",
          blocks: [
            {
              id: "corrections",
              kind: "text",
              text: "Request corrections within five business days. Match the invoice to the accepted quantities before paying.",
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

export const storyGone = {
  version: {
    record: "Webinar slides",
    title: "The version of November\u00a018 was deleted",
    line: `${approver.name} deleted it on November 25. “Wrong prices”`,
    action: "Open the newest, December 4",
    detail: "The December 4 version is still available.",
  },
  request: {
    title: `${policy.by} took this request back`,
    line: `“${storyDecision.file.title}” · November 25`,
    action: "Next request",
    note: `Waiting on you: ${payment.q}`,
  },
  entry: {
    title: "The refund policy was erased",
    line: `${approver.name} erased it on November 25.`,
    action: "Back to Knowledge",
  },
  long: {
    title:
      "The consolidated refund policy for international retail orders was erased",
    line: `${approver.name} erased it on November 25. “The current policy covers every region.”`,
    action: "Open Knowledge",
  },
} as const;

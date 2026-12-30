import { agent, space, world } from "../../story-data/world";
import type { AnswerCardOptions, AnswerCardRequest } from "./answer-card";

type Frame = {
  label: string;
  request: AnswerCardRequest;
  answerOptions?: AnswerCardOptions;
};

function required<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "An answer card needs the related records to show the request and its effects.",
    );
  return value;
}

function context(id: string, targetKey: string, targetTitle: string) {
  const request = required(world.requests.find((item) => item.id === id));
  const asker = required(agent(request.agent));
  const targetArea = targetKey.startsWith("G-") ? "goals" : "tasks";
  return {
    id,
    question: request.q,
    age: request.age,
    space: required(space(request.space)).name,
    target: {
      objectKey: targetKey,
      title: targetTitle,
      href: `/${world.org.slug}/${request.space}/${targetArea}/${targetKey}`,
    },
    asker: {
      name: asker.name,
      tint: asker.tint,
      forName:
        asker.sponsor === world.me.person ? "you" : asker.sponsor.split(" ")[0],
      harness: { harness: asker.harness, provenance: "verified" as const },
    },
    original: request,
  };
}

const question = context("r2", "T-41", "Refunds batch 3");
const approval = context("r1", "G-6", "Vendor payments");
const review = context("r3", "T-44", "Merge discount rules");
const goal = context("r4", "G-1", "Crew launch");
const already = context("r6", "G-4", "Crew pricing page");
const invoice = required(
  world.files.find((file) => file.name === "tidewater-invoice-oct.pdf"),
);
const goalChange = required(goal.original.change);
const [goalCheckKey, ...goalCheckTitle] = goalChange.adds.split(" ");
if (!goalCheckKey || !goalCheckTitle.length) {
  throw new Error(
    "The goal decision needs the key and wording of the added check.",
  );
}

const questionOptions = question.original.options.map((label, index) => ({
  id: String(index + 1),
  label,
  ...(label === "Write another answer" ? { own: true as const } : {}),
}));

const questionFrame: Frame = {
  label: "Question",
  request: {
    ...question,
    kind: "Question",
    blocking: question.original.blocking,
    why: question.original.why,
    meanwhile: question.original.meanwhile,
    fallback: question.original.fallback,
  },
  answerOptions: { options: questionOptions },
};

export const reviewFrame: Frame = {
  label: "Review",
  request: {
    ...review,
    kind: "Review",
    review: {
      title: "Discount rule · merged",
      summary: "2 rules into 1",
      rules: [
        { text: "Members get 10% off every order" },
        { text: "Seasonal sales take 10% off for everyone" },
        {
          text: "Only one discount per order; the larger one applies",
          added: true,
        },
        { text: "The student discount stays 20%" },
      ],
      replaces: "Replaces Member discount and Seasonal sale",
    },
  },
  answerOptions: {
    options: [
      {
        id: "accept",
        label: "Accept",
        outcome: {
          verb: "Accepted",
          subject: "the change",
          status: { object: "review", state: "accepted" },
        },
      },
      {
        id: "return",
        label: "Send back…",
        editor: {
          placeholder: "What Quill should change",
          submitLabel: "Send back",
        },
        outcome: {
          verb: "Sent back",
          subject: "the change",
          status: { object: "review", state: "returned" },
        },
      },
    ],
  },
};

export const frames = {
  question: questionFrame,
  approval: {
    label: "Approval",
    request: {
      ...approval,
      kind: "Approval",
      approval: {
        amount: "$1,240.00",
        payee: "Tidewater Print",
        period: "October",
        attachment: {
          name: invoice.name,
          size: invoice.size,
          href: `/${world.org.slug}/${invoice.space}/${invoice.directory}/${encodeURIComponent(invoice.name)}`,
        },
      },
    },
    answerOptions: {
      options: [
        {
          id: "approve",
          label: "Approve $1,240.00 to Tidewater Print",
          outcome: {
            verb: "Approved",
            subject: "$1,240.00 to Tidewater Print",
            status: { object: "request", state: "approved" },
          },
        },
        {
          id: "decline",
          label: "Decline…",
          editor: { placeholder: "Why you decline", submitLabel: "Decline" },
          outcome: {
            verb: "Declined",
            subject: approval.original.fig,
            status: { object: "request", state: "declined" },
          },
        },
      ],
    },
  },
  review: reviewFrame,
  goal: {
    label: "Goal decision",
    request: {
      ...goal,
      kind: "Goal decision",
      proposal: {
        previousDeadline: required(goalChange.due[0]),
        newDeadline: required(goalChange.due[1]),
        check: {
          objectKey: goalCheckKey,
          title: goalCheckTitle.join(" "),
        },
        rationale: {
          agent: { name: goal.asker.name, tone: "tint-1" },
          text: goal.original.why,
        },
        href: `${goal.target.href}?request=R-4`,
      },
    },
  },
  answered: {
    ...questionFrame,
    label: "Answered",
    answerOptions: {
      options: questionOptions,
      initialState: {
        kind: "recorded",
        pick: {
          option: required(questionOptions[0]),
          keyboard: false,
        },
        time: "10:24 AM",
      },
    },
  },
  already: {
    label: "Already answered",
    request: { ...already, kind: "Question" },
    answerOptions: {
      options: [],
      alreadyAnswered: { answer: "Keep 20%", time: "10:24 AM" },
    },
  },
  worst: {
    label: "Worst case",
    request: {
      id: "worst",
      kind: "Question",
      question:
        "Before I send the October payout run, should I pay Überweisung an Müller GmbH the full $1,240,000.00? Their invoice is $3,180.00 above the purchase order, and their bank details changed on Nov 18. If you would rather wait, I can hold this one vendor, pay the other 41 today, then ask again on Monday.",
      age: "4 h",
      blocking: true,
      space: required(space("ops")).name,
      asker: { name: "Reconciliation helper for EMEA" },
      target: {
        objectKey: "T-49",
        title:
          "Reconcile each vendor invoice from October against the bank export and flag all mismatches",
        href: `/${world.org.slug}/ops/tasks/T-49`,
      },
    },
    answerOptions: {
      options: [
        "Pay $1,240,000.00 in full",
        "Hold Überweisung an Müller GmbH",
        "請求書の確認",
        "Write another answer",
      ].map((label, index) => ({
        id: String(index + 1),
        label,
        ...(label === "Write another answer" ? { own: true as const } : {}),
      })),
    },
  },
} satisfies Record<string, Frame>;

export type FrameId = keyof typeof frames;

import { relaySponsor, sampleProposalDecision } from "./proposal-decisions";
import { englishTranslator } from "./translator";
import type { KindActor } from "@lorebay/ui/kind-mark";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { agent, person, world } from "@lorebay/ui/story-data";
import { personLabel } from "@lorebay/ui/person-label";
import { routePath } from "../routes";
import { agentName } from "../agent-name";
import { knowledgeProposalName } from "../tables/request-name";
import type {
  Outcome,
  Receipt,
  Request,
} from "../views/spaces/requests/request";
import { requiredFixture } from "./required-fixture";
import { reviewRequests } from "./review-evidence";
import { octoberPrintGate } from "./inbox";
import { spaceKnowledgeRoot } from "./knowledge";
import { entriesIn } from "../views/spaces/knowledge/library/model";

function spaceLink(id: string) {
  const space = requiredFixture(
    world.spaces.find((entry) => entry.id === id),
    `space ${id}`,
  );
  return {
    id: space.id,
    label: space.name,
    href: routePath("space", { namespace: world.org.slug, space: space.id }),
  };
}

function agentIdentity(name: string): {
  actor: KindActor;
  provenance: readonly ProvenanceSegment[];
  sponsor: string;
  displayName: string;
} {
  const entry = requiredFixture(agent(name), `agent ${name}`);
  const displayName = agentName(
    englishTranslator,
    entry.name,
    { id: entry.sponsorId, name: entry.sponsor },
    world.me.personal,
  );
  return {
    actor: { name: entry.name, type: "agent", tint: entry.tint },
    provenance: [{ kind: "agent", name: displayName }],
    sponsor: entry.sponsor,
    displayName,
  };
}

function taskRecord(key: string) {
  return requiredFixture(
    world.tasks.find((entry) => entry.key === key),
    `task ${key}`,
  );
}

function requestRecord(id: string) {
  return requiredFixture(
    world.requests.find((entry) => entry.id === id),
    `request ${id}`,
  );
}

const crewMeta = spaceLink("crew");
const opsMeta = spaceLink("ops");
const researchMeta = spaceLink("research");

export const focusedCrewSpace = { href: crewMeta.href, label: crewMeta.label };
export const focusedOpsSpace = { href: opsMeta.href, label: opsMeta.label };
export const focusedResearchSpace = {
  href: researchMeta.href,
  label: researchMeta.label,
};

export const focusedHarbor = agentIdentity("Harbor");
export const focusedQuill = agentIdentity("Quill");
export const focusedScout = agentIdentity("Scout");

const launchScheduleTask = taskRecord("T-22");
const tidewaterTask = taskRecord("T-38");
const launchDatePrompt = requestRecord("r14");
const tidewaterPaymentPrompt = requestRecord("r1");

export const focusedStandaloneQuestion: Request = {
  id: "R-12",
  targetRequestId: "R-12",
  kind: "Question",
  asker: focusedHarbor.actor.name,
  askerLabel: focusedHarbor.displayName,
  askerSponsor: focusedHarbor.sponsor,
  age: launchDatePrompt.age,
  minutes: 840,
  blocking: true,
  target: {
    spaceId: crewMeta.id,
    section: "tasks",
    title: "",
  },
  question: launchDatePrompt.q,
  options: [
    { id: "opt-dec-10", label: "Dec 10", recommended: true },
    { id: "opt-dec-12", label: "Dec 12" },
  ],
  why: "why" in launchDatePrompt ? launchDatePrompt.why : undefined,
  meanwhile:
    "meanwhile" in launchDatePrompt ? launchDatePrompt.meanwhile : undefined,
};

export const focusedTaskApproval: Request = {
  id: "R-14",
  targetRequestId: "R-14",
  kind: "Approval",
  asker: focusedScout.actor.name,
  askerLabel: focusedScout.displayName,
  askerSponsor: focusedScout.sponsor,
  age: tidewaterPaymentPrompt.age,
  minutes: 120,
  blocking: true,
  target: {
    spaceId: opsMeta.id,
    section: "tasks",
    objectKey: tidewaterTask.key,
    title: tidewaterTask.title,
    href: routePath("task", {
      namespace: world.org.slug,
      space: opsMeta.id,
      key: tidewaterTask.key,
    }),
  },
  question: tidewaterPaymentPrompt.q,
  approval: {
    values: [
      { name: "Payee", value: "Tidewater Print" },
      { name: "Amount", value: tidewaterPaymentPrompt.fig },
      { name: "Period", value: "October" },
    ],
  },
  meanwhile: "Holding the print order until approved.",
};

export const focusedGateApproval: Request = {
  ...focusedTaskApproval,
  approval: {
    ...requiredFixture(focusedTaskApproval.approval, "payment approval"),
    gate: `G-3 · Ask before: '${octoberPrintGate}'`,
  },
};

export const focusedLongApproval: Request = {
  ...focusedTaskApproval,
  id: "R-15",
  targetRequestId: "R-15",
  question:
    "Approve the October print production invoice and rush courier dispatch?",
  why: "The launch mailer must reach the regional print depot before Friday noon so Starter kits arrive with the first onboarding cohort.",
  approval: {
    values: [
      { name: "Payee", value: "Tidewater Print" },
      { name: "Invoice", value: "TP-2026-1048" },
      { name: "Amount", value: tidewaterPaymentPrompt.fig },
      { name: "Period", value: "October" },
      { name: "Cost center", value: "Ops & launch fulfillment" },
      { name: "Print run", value: "400 Starter launch kits" },
      { name: "Paper stock", value: "Matte recycled 170 gsm" },
      { name: "Proof check", value: "Signed off by Dana Brooks" },
      { name: "Courier", value: "Harbor Freight Express" },
      { name: "Drop window", value: "Thursday 2:00–5:00 PM" },
      { name: "Destination", value: "Portland fulfillment hub" },
      { name: "Budget remaining", value: "$1,820 after approval" },
    ],
  },
  meanwhile:
    "Holding the print order and courier booking until approved. Confirming now releases the queued purchase order and notifies Ops.",
};

export const focusedTaskQuestion: Request = {
  id: "R-18",
  targetRequestId: "R-18",
  kind: "Question",
  asker: focusedHarbor.actor.name,
  askerLabel: focusedHarbor.displayName,
  askerSponsor: focusedHarbor.sponsor,
  age: "25 min",
  minutes: 25,
  blocking: true,
  target: {
    spaceId: crewMeta.id,
    section: "tasks",
    objectKey: launchScheduleTask.key,
    title: launchScheduleTask.title,
    href: routePath("task", {
      namespace: world.org.slug,
      space: crewMeta.id,
      key: launchScheduleTask.key,
    }),
  },
  question: "Should the launch email link directly to the Crew FAQ?",
  options: [
    { id: "opt-link-faq", label: "Link the Crew FAQ", recommended: true },
    { id: "opt-email-only", label: "Send the email alone" },
  ],
  why: "Support asked customers to see the Crew support notes before replying.",
  meanwhile: "Finishing the Fleet subject lines.",
};

const formerPriya = {
  ...requiredFixture(person("priya"), "Priya Nair"),
  former: true,
};

export const focusedPassedOnQuestion: Request = {
  ...focusedTaskQuestion,
  movedReason: `Passed to you from \u2068${personLabel(englishTranslator, formerPriya)}\u2069: removed from the org.`,
};

export const focusedSpacelessQuestion: Request = {
  id: "019ba8d1-c480-7e21-9a4b-6c0d8e2f1a35",
  targetRequestId: undefined,
  kind: "Question",
  asker: focusedQuill.actor.name,
  askerLabel: focusedQuill.displayName,
  askerSponsor: focusedQuill.sponsor,
  age: "6 min",
  minutes: 6,
  blocking: false,
  target: {
    spaceId: "",
    section: "tasks",
    title: "",
  },
  question: "Keep Friday morning launch digests at 9:00 AM UTC?",
  options: [
    { id: "opt-friday", label: "Keep Friday 9:00 AM UTC", recommended: true },
    { id: "opt-monday", label: "Move to Monday 9:00 AM UTC" },
  ],
  why: "Digest delivery summarizes workspace activity every Friday.",
};

export const focusedResolvedOutcome: Outcome = {
  verb: "Answered",
  answer: "Dec 10",
};

export const focusedResolvedReceipt: Receipt = {
  words: "You answered “Dec 10”",
  detail: "on the web",
  when: "9:14 AM",
  trail: {
    answered: "9:14 AM",
    pickedUp: "9:15 AM",
    addressed: "Answered",
    href: routePath("task", {
      namespace: world.org.slug,
      space: crewMeta.id,
      key: launchScheduleTask.key,
    }),
  },
};

export const focusedWithdrawnNotice: Receipt = {
  words: "Request withdrawn",
  detail: "Harbor withdrew this request.",
  when: "9:20 AM",
};

export const focusedStaleNotice: Receipt = {
  words: "Decision recorded earlier",
  detail: "Dana Brooks answered Dec 12 before your change reached the server.",
  when: "9:16 AM",
};

export const focusedStaleOutcome: Outcome = {
  verb: "Answered",
  answer: "Dec 12",
  actor: "Dana Brooks",
  channel: "on the web",
};

export const focusedUnsentAnswer =
  "Send Starter on Dec 10 and Fleet on Dec 12.";

export const focusedLongUnsentAnswer = [
  focusedUnsentAnswer,
  "Starter can go first because the support team has reviewed the onboarding notes. Before the morning send, please check that the help links point to the new guide and that the example screenshots show the new welcome page.",
  "Keep the Fleet email scheduled for Thursday. The release is the same for every team, but Fleet customers use a different setup path. Put the migration instructions in the body of the email so their admins can forward the steps without having to share a private link.",
  "Dana has the final recipient list. Please compare it with the names already on the pilot announcement and leave those recipients on the follow-up list. They should get the summary of what changed since the pilot, along with the same support contact as everyone else.",
  "Before scheduling either email, open the preview on a phone and check the first paragraph, the call to action and the plain-text version. Ask Miles to review the French subject line before the Starter send, and save the final copies alongside the release notes so the support team can find them later.",
  "If the help guide is delayed, hold the affected email and tell the support team which date changed. The other email can still go out once its own links and recipient list are ready.",
].join("\n\n");

export const focusedRelayedReceipt: Receipt = {
  words: "You answered “Dec 10”",
  detail: `in chat, relayed by ${focusedHarbor.actor.name} (Claude), which raised ${focusedStandaloneQuestion.targetRequestId ?? focusedStandaloneQuestion.id} · ${world.me.name} said “Go with Dec 10 before the call.”`,
  when: "9:18 AM",
};

const workingTask = taskRecord("T-47");
const workingQuestion = knowledgeProposalName(englishTranslator, {
  requested_by: focusedQuill.sponsor,
  requester_agent_name: focusedQuill.actor.name,
  target: null,
  proposals: reviewRequests.severalChanges.review.proposals,
  task: { key: workingTask.key, title: workingTask.title },
});

export const focusedKnowledgeBatch: Request = {
  id: "R-45",
  targetRequestId: "R-45",
  kind: "Review",
  asker: focusedQuill.actor.name,
  askerLabel: focusedQuill.displayName,
  askerSponsor: focusedQuill.sponsor,
  age: "3 h",
  minutes: 180,
  blocking: true,
  target: {
    spaceId: researchMeta.id,
    section: "tasks",
    objectKey: workingTask.key,
    title: workingTask.title,
    href: routePath("task", {
      namespace: world.org.slug,
      space: researchMeta.id,
      key: workingTask.key,
    }),
  },
  question: workingQuestion,
  review: reviewRequests.severalChanges.review,
};

const batchProposal = requiredFixture(
  reviewRequests.severalChanges.review.proposals[0],
  "batch change",
);
const batchProposals = entriesIn(spaceKnowledgeRoot("crew"))
  .slice(0, 10)
  .map((entry) => {
    const wrap = "Name the person who keeps this page up to date.";
    const before = {
      name: entry.name,
      path: [...(entry.canonicalPath ?? []), entry.slug ?? entry.name].join(
        "/",
      ),
      summary: entry.summary,
      rule: entry.rule ?? false,
    };
    return {
      ...batchProposal,
      id: entry.id,
      title: entry.name,
      rationale: "Make the owner of each guide clear.",
      before,
      previousBody: entry.body,
      change: {
        ...batchProposal.change,
        hash: entry.id,
        difference: [`${entry.body}\n\n{+${wrap}+}`],
        entry: { ...before, files: [], body: `${entry.body}\n\n${wrap}` },
      },
    };
  });

function reviewBatch(proposals: typeof batchProposals) {
  return {
    ...focusedKnowledgeBatch,
    question: englishTranslator("web.requests.name.knowledgeChangesFrom", {
      count: proposals.length,
      title: workingTask.title,
    }),
    review: { kind: "knowledge", proposals },
  } satisfies Request;
}

export const focusedLongKnowledgeBatch = reviewBatch(batchProposals);
export const focusedBatchWithRefusal = reviewBatch(batchProposals.slice(0, 4));
export const focusedTwoChangeBatch = reviewBatch(batchProposals.slice(0, 2));

export const lateKnowledgeChange = requiredFixture(
  focusedLongKnowledgeBatch.review.proposals.at(-2),
  "late batch change",
);
export const lastKnowledgeChange = requiredFixture(
  focusedLongKnowledgeBatch.review.proposals.at(-1),
  "last batch change",
);

const mixedBatch = reviewBatch(batchProposals.slice(0, 4));
const mixedProposals = mixedBatch.review.proposals.map((proposal, index) => ({
  ...proposal,
  state: index === 2 ? ("declined" as const) : ("approved" as const),
  decidedBy: index === 1 || index === 2 ? relaySponsor : world.me.name,
  takenBackBy: index === 3 ? world.me.name : undefined,
  decision:
    index < 3
      ? sampleProposalDecision(
          mixedBatch.id,
          proposal.entry.id,
          index === 0 ? "direct" : index === 1 ? "approval" : "decline",
        )
      : undefined,
}));

export const focusedPendingRelayBatch: Request = {
  ...mixedBatch,
  changes: mixedProposals.map(({ id, title, previousBody, change }) => ({
    id,
    title,
    before: previousBody,
    after: change.entry.body,
  })),
  review: {
    kind: "knowledge",
    proposals: mixedProposals.map((proposal, index) =>
      index < 2
        ? proposal
        : {
            ...proposal,
            state: "open",
            decidedBy: undefined,
            takenBackBy: index === 3 ? proposal.takenBackBy : undefined,
            decision: undefined,
          },
    ),
  },
};

export const focusedResolvedRelayBatch: Request = {
  ...mixedBatch,
  review: undefined,
};
export const focusedRelayBatchOutcome: Outcome = {
  verb: "Resolved",
  channel: "",
  closingKnowledgeDecision: englishTranslator(
    "web.requests.resolved.closingKnowledgeDecision",
    {
      decision: "approve_knowledge",
      named: "yes",
      title: requiredFixture(mixedProposals[0], "closing batch approval").title,
      takeBack: "none",
      name: "",
    },
  ),
  answer: "2 approved · 1 declined · 1 taken back",
  message: "2 approved · 1 declined · 1 taken back",
  knowledgeDecisions: mixedProposals.map(
    ({ id, title, state, decidedBy, takenBackBy, decision }) => ({
      id,
      words: englishTranslator("web.requests.resolved.knowledgeChangeOutcome", {
        title,
        status: takenBackBy
          ? "takenBack"
          : state === "declined"
            ? "rejected"
            : state,
        name: takenBackBy ?? "",
      }),
      actor: takenBackBy ? null : decidedBy,
      reason: null,
      decision,
    }),
  ),
};

import { agentName } from "../agent-name";
import { englishTranslator } from "./translator";
import type { GoalConfirmation } from "../api/goal-confirmation";
import type { InboxDecision } from "../api/requests";
import { routePath } from "../routes";
import type {
  Person,
  Relay,
  StepUpAgent,
  StepUpQuestion,
  StepUpRequest,
} from "../views/spaces/requests/step-up/model";
import { stepUpChannel } from "../views/spaces/requests/step-up/model";
import { knowledgeLinks } from "../views/spaces/knowledge/library/model";
import type { OwnAgentApproval } from "../views/spaces/requests/own-agent-approval/model";
import type { Target } from "../views/spaces/requests/request";
import { agent, person, space, world } from "@lorebay/ui/story-data";
import {
  octoberPrintGate,
  relayedRequest,
  requests,
  resolvedToday,
  spaceHref,
  stateRequests,
  storyGoalEvidence,
  storyGoalReady,
} from "./inbox";
import { quotedWords } from "./goal-words";
import { knowledgeSample, projectLibrary, reviewFixture } from "./knowledge";
import { recordsFor } from "./task-files";
import {
  confidence,
  decisions,
  headline,
  nextStep,
  scenes,
  tested,
} from "./task-rows";

function required<T>(value: T | undefined, key: string): T {
  if (value === undefined) throw new Error(`Missing Step-up sample: ${key}`);
  return value;
}

function actor(name: string): Person {
  const match = required(
    world.people.find(
      ({ name: fullName }) => fullName.split(" ")[0] === name,
    ) ?? person(name),
    name,
  );
  return { name: match.name, initials: match.initial };
}

function agentActor(name: string): StepUpAgent & { kind: "agent" } {
  const record = required(agent(name), name);
  return {
    name: record.name,
    kind: "agent",
    harness: record.harness,
    tone: `tint-${String(record.tint) as "1" | "2" | "3"}`,
    sponsor: record.sponsor,
  };
}

export const stepUpLinks = {
  inbox: routePath("inbox"),
  members: routePath("members", { namespace: world.org.slug }),
};

function scopedTarget(target: Target): StepUpRequest["target"] {
  return {
    ...target,
    space: required(space(target.spaceId), target.spaceId).name,
    objectId: target.objectKey,
  };
}

export const stepUpActor = {
  name: world.me.name,
  initials: world.me.initial,
};
const gate = required(
  requests.find((request) => request.id === "R-33"),
  "R-33",
);
const result = required(
  requests.find((request) => request.id === "R-35"),
  "R-35",
);
const goal = required(
  stateRequests("goal-achieved", false, true).find(({ id }) => id === "R-41"),
  "R-41",
);
const achievement = storyGoalEvidence;
const ruleProposal = required(
  reviewFixture("rule-approval").queue.find(({ id }) => id === "R-15"),
  "R-15",
);
const rule = required(
  ruleProposal.changes.find(({ id }) => id === "r15-rule"),
  "r15-rule",
);
const ruleVersion = required(rule.revision, rule.id);
const rulePreview = projectLibrary(
  knowledgeSample("default").root,
  [ruleProposal],
  {
    [rule.id]: { kind: "approved", revision: ruleVersion },
  },
);
const ruleLink = required(
  knowledgeLinks(rulePreview, `${spaceHref("crew")}/knowledge`).markdown[
    rule.entryId
  ],
  rule.entryId,
);
const members = {
  title: "Rowanfield Members",
  href: stepUpLinks.members,
  objectId: "priya",
};
const longEvidence: Readonly<Record<string, string>> = {
  "C-1":
    "Customer research interviews with signed approval for the final wording from each customer’s communications team",
  "C-2":
    "Editorial review notes comparing the full customer quotations with the recordings and transcript excerpts",
  "C-3":
    "Publication checklist showing each customer’s written approval, approved attribution, and scheduled publication date",
};

function goalDecision(claimed: boolean, worst: boolean, revised = false) {
  const revision = revised ? 3 : claimed ? 2 : 1;
  const asker = agentActor(goal.asker);
  const checks: GoalConfirmation["checks"] = achievement.checks.map((check) => {
    const evidence = {
      label: worst ? (longEvidence[check.key] ?? check.proof) : check.proof,
      url: check.href,
      attached: null,
    };
    const finding = {
      key: check.key,
      wording: quotedWords(
        revised && check.key === "C-2"
          ? "Every published quote matches the signed interview notes"
          : check.text,
        storyGoalReady.owner,
      ),
      state_line: `${check.by} · ${check.when}`,
      source: check.by,
    };
    return claimed && check.claim
      ? { ...finding, state: "claimed_pass", evidence: [evidence] }
      : {
          ...finding,
          state: "passed",
          evidence: [evidence],
          corroboration: check.claim,
        };
  });
  return {
    id: goal.id,
    namespace: world.org.slug,
    requestKey: goal.id,
    asker: worst
      ? { ...asker, sponsor: world.worstCase.longNonLatinName }
      : asker,
    age: goal.age,
    target: scopedTarget(goal.target),
    claim: worst
      ? "The account teams reviewed the interview transcripts, checked each quotation against the original recording, and confirmed in writing that we can publish the three customer stories. The supporting records include the approved wording and the dates for each customer’s review."
      : undefined,
    subject: {
      kind: "goal",
      title: "Confirm Q4 customer stories?",
      confirm: "Confirm achieved",
      consequence: "Takes Tide off this goal · tells 1 working task’s agent",
      revision,
      preview: {
        revision,
        checks,
        effects: [achievement.effect],
        spend: [achievement.spend],
      },
    },
  } satisfies StepUpRequest;
}

const resultTaskId = required(result.target.objectKey, result.id);
const resultVersion = 2;
const faqPassage = (block: string) =>
  `${routePath("file", {
    namespace: world.org.slug,
    space: "crew",
    path: `${resultTaskId}/crew-faq.md`,
  })}#${block}`;
const goalId = required(goal.target.objectKey, goal.id);

function stepUpAction(
  operation: InboxDecision["operation"],
  label: string,
  bound: InboxDecision["bound"],
): InboxDecision {
  return {
    operation,
    label,
    bound,
    required_parts: [],
    requires_step_up: true,
    channel_limit: "step_up_page",
  };
}

const ruleAgent = required(agent(ruleProposal.agent), ruleProposal.agent);
const ruleSponsor = required(
  world.people.find(({ name }) => name === ruleProposal.sponsor),
  ruleProposal.sponsor,
);
const ruleBinding = {
  spaceId: "crew",
  requestId: ruleProposal.id,
  batchKey: ruleProposal.id,
  entryId: rule.entryId,
  proposalId: rule.id,
  hash: `${rule.id}:${ruleVersion}`,
};
const ruleDecision = {
  proposal: ruleBinding.proposalId,
  hash: ruleBinding.hash,
};
const ruleEntry = {
  id: rule.entryId,
  key: "K-3",
  short_link: ruleLink.href,
  path: `pricing/${rule.entryId}`,
};
const ruleRequest = {
  id: ruleProposal.id,
  key: ruleProposal.id,
  short_link: routePath("request", {
    namespace: world.org.slug,
    space: ruleBinding.spaceId,
    key: ruleProposal.id,
  }),
};

const gateTerm = (name: string) =>
  gate.approval.values.find((row) => row.name === name)?.value;
const gateAmount = required(gateTerm("Amount"), gate.id);
const gatePayee = required(gateTerm("Payee"), gate.id);
const gatePeriod = required(gateTerm("Period"), gate.id);

export const stepUpRecords = {
  goal: goalDecision(false, false),
  claimed: goalDecision(true, false),
  claimedRevised: goalDecision(true, false, true),
  worst: goalDecision(false, true),
  gate: {
    namespace: world.org.slug,
    id: gate.id,
    requestKey: gate.id,
    asker: agentActor(gate.asker),
    age: gate.age,
    openedFrom: "Claude Code",
    target: scopedTarget(gate.target),
    claim: gate.question,
    subject: {
      kind: "gate",
      title: "Approve the October print payment?",
      confirm: `Approve ${gateAmount} to ${gatePayee}`,
      consequence: "Tide can send the October print order.",
      amount: gateAmount,
      payee: gatePayee,
      period: gatePeriod,
      gate: octoberPrintGate,
    },
  },
  removal: {
    namespace: world.org.slug,
    id: "R-52",
    requestKey: "R-52",
    asker: agentActor("Lark"),
    target: members,
    claim: "Remove Priya Nair from Rowanfield.",
    subject: {
      kind: "removal",
      title: "Approve Priya Nair’s removal?",
      confirm: "Approve removing Priya Nair",
      consequence: "Lark is told at its next call.",
      access: [
        "Priya loses access to Rowanfield now.",
        "Priya’s work stays as a former member’s.",
      ],
      ends: [
        { id: "agent", label: "1 agent", value: "Quill disconnects" },
        { id: "pursuit", label: "1 pursuit", value: "Released" },
        { id: "started-task", label: "1 started task", value: "Canceled" },
        {
          id: "planned-task",
          label: "1 planned task",
          value: "Returns to Planned",
        },
        { id: "task-request", label: "1 task request", value: "Withdrawn" },
        { id: "personal-token", label: "1 personal token", value: "Ends" },
        { id: "cli-sign-in", label: "1 CLI sign-in", value: "Ends" },
      ],
      successor: actor("jordan"),
      succession: "Longest-serving remaining space Owner",
      takesOver: [
        {
          id: "goal",
          label: `${world.spaces.find(({ id }) => id === "crew")?.name ?? "Crew launch"} · 1 goal (Launch FAQ)`,
          value: actor("jordan").name,
        },
        {
          id: "space-request",
          label: `${world.spaces.find(({ id }) => id === "crew")?.name ?? "Crew launch"} · 1 open space request (Crew copy review)`,
          value: actor("jordan").name,
        },
      ],
    },
  },
  result: {
    namespace: world.org.slug,
    id: result.id,
    requestKey: result.id,
    asker: agentActor(result.asker),
    age: result.age,
    openedFrom: "Claude Code",
    target: scopedTarget(result.target),
    subject: {
      kind: "result",
      title: "Accept version 2 of the Crew FAQ and emails?",
      confirm: "Accept version 2",
      consequence: "Accepting version 2 closes this review and tells Harbor.",
      declineTitle: "Decline version 2 of the Crew FAQ and emails?",
      changesTitle: "Request changes to version 2?",
      taskId: resultTaskId,
      boundVersion: resultVersion,
      authority: {
        taskId: resultTaskId,
        requestId: result.id,
        version: resultVersion,
        decisions: [
          stepUpAction("accept_task", "Accept version 2", {
            task: resultTaskId,
            version: resultVersion,
          }),
          stepUpAction("return_task", "Request changes", {
            task: resultTaskId,
            version: resultVersion,
          }),
          stepUpAction("decline_task", "Decline version 2", {
            task: resultTaskId,
            version: resultVersion,
          }),
        ],
      },
      result: {
        kind: "result",
        task: {
          agent: {
            id: required(agent(result.asker), result.asker).id,
            name: result.asker,
          },
          result: {
            version: resultVersion,
            headline,
            deliverables: recordsFor("review", false)
              .filter(({ kind }) => kind !== "link")
              .map((file, index) => ({
                id: file.id,
                key: `F-${String(index + 1)}`,
                short_link: routePath("file", {
                  namespace: world.org.slug,
                  space: "crew",
                  path: `${resultTaskId}/${file.filename ?? file.title}`,
                }),
                name: file.filename ?? file.title,
                kind: file.kind,
                role:
                  file.group === "review"
                    ? ("requested" as const)
                    : ("supporting" as const),
                hidden: [],
              })),
            decisions: decisions.map((text, index) => ({
              text,
              checkpoint: `decision-${String(index)}`,
            })),
            verified: tested.map((item) => {
              const priya = required(
                world.people.find(({ name }) => name.startsWith("Priya")),
                "Priya",
              );
              const harbor = required(agent("Harbor"), "Harbor");
              const evidence = item.evidence
                ? {
                    label: item.evidence,
                    href: routePath("file", {
                      namespace: world.org.slug,
                      space: "crew",
                      path: `${resultTaskId}/${item.evidence}`,
                    }),
                    attached: null,
                  }
                : null;
              const state =
                item.state === "passed"
                  ? ("checked" as const)
                  : item.state === "claimed"
                    ? ("claimed_pass" as const)
                    : item.state === "failed"
                      ? ("failed" as const)
                      : ("not_run" as const);
              const outcome =
                item.state === "passed"
                  ? "Passed"
                  : item.state === "claimed"
                    ? "Agent claimed pass"
                    : item.state === "failed"
                      ? "Failed"
                      : "Not run";
              const outcomes =
                item.state === "unchecked"
                  ? []
                  : [
                      item.state === "passed"
                        ? {
                            pass: true,
                            by: {
                              id: priya.id,
                              name: priya.name,
                              kind: "person" as const,
                            },
                            evidence: null,
                            note: item.words ?? null,
                            at: "2026-11-24T10:41:00Z",
                            independent: true,
                          }
                        : {
                            pass: item.state !== "failed",
                            by: {
                              id: harbor.id,
                              name: harbor.name,
                              kind: "agent" as const,
                            },
                            evidence: null,
                            note: item.words ?? null,
                            at: "2026-11-24T10:30:00Z",
                            independent: false,
                          },
                    ];
              return {
                key: item.id,
                what: item.title,
                outcome,
                evidence,
                outcomes,
                state,
                checkpoint: item.id,
              };
            }),
            open: [
              {
                text: "Is 25 the right user limit? I took it from the plan sheet.",
                checkpoint: "question",
                passage: {
                  label: "Crew FAQ · answer 4",
                  href: faqPassage("a4"),
                  attached: null,
                },
              },
              {
                text: confidence.words,
                checkpoint: "question",
                passage: {
                  label: "Crew FAQ · answer 9",
                  href: faqPassage("a9"),
                  attached: null,
                },
              },
            ],
            next: nextStep,
            confidence: {
              level: "medium",
              reason: confidence.words,
            },
          },
          verified_count: "1 of 3 checked",
          related_tasks: [
            {
              task_id: "T-22",
              key: "T-22",
              title: scenes.waiting.title,
              review: "unreviewed",
            },
            {
              task_id: "T-29",
              key: "T-29",
              title: scenes.failed.title,
              review: "declined",
            },
            {
              task_id: "T-51",
              key: "T-51",
              title: scenes.delivered.title,
              review: "unreviewed",
            },
            {
              task_id: "T-44",
              key: "T-44",
              title: "Merge discount rules",
              review: "accepted",
            },
          ],
        },
      },
    },
  },
  rule: {
    namespace: world.org.slug,
    id: ruleProposal.id,
    requestKey: ruleProposal.id,
    asker: agentActor(ruleProposal.agent),
    age: ruleProposal.age,
    openedFrom: "Codex",
    target: {
      ...ruleLink,
      section: "knowledge",
      spaceId: ruleBinding.spaceId,
      objectId: ruleBinding.entryId,
      space: required(space(ruleBinding.spaceId), ruleBinding.spaceId).name,
    },
    claim: ruleProposal.rationale,
    subject: {
      kind: "rule",
      title: "Add the Crew plan Rule?",
      confirm: "Approve Rule change",
      consequence: "This adds the Rule to Crew launch.",
      change: {
        before: rule.before,
        after: rule.after,
        version: ruleVersion,
      },
      knowledge: {
        binding: ruleBinding,
        decisions: [
          stepUpAction(
            "approve_knowledge",
            "Approve Rule change",
            ruleDecision,
          ),
          stepUpAction(
            "decline_knowledge",
            "Decline Rule change",
            ruleDecision,
          ),
        ],
        review: {
          kind: "knowledge",
          proposals: [
            {
              id: ruleBinding.proposalId,
              title: rule.title,
              request: ruleRequest,
              entry: ruleEntry,
              proposed_by: {
                kind: "agent",
                id: ruleAgent.id,
                name: ruleAgent.name,
                vendor: { name: ruleAgent.vendor, strength: "declared" },
                for: { id: ruleSponsor.id, name: ruleSponsor.name },
                at: "2026-11-25T10:42:00Z",
              },
              rationale: ruleProposal.rationale,
              written_for: null,
              state: "open",
              out_of_date: false,
              rule_change: true,
              viewed: true,
              complete: true,
              before: null,
              placement: rule.placement,
              similar: rule.similar ? [...rule.similar] : undefined,
              effects: [
                "Every agent reads this at session start.",
                "Rules limit 72% → 74%.",
              ],
              previousBody: rule.before,
              change: {
                hash: ruleBinding.hash,
                entry: {
                  path: ruleEntry.path,
                  name: ruleProposal.title,
                  summary: "What an agent may claim about Crew.",
                  body: rule.after,
                  rule: true,
                  files: [],
                },
                folder: [ruleProposal.folder],
                difference: [`{+${rule.after}+}`],
                text_changed: true,
              },
            },
          ],
        },
      },
      placement: rule.placement,
      similar: rule.similar,
      effects: [
        "Every agent reads this at session start.",
        "Rules limit 72% → 74%.",
      ],
      declineTitle: "Decline the Crew plan Rule?",
    },
  },
  goalChange: {
    namespace: world.org.slug,
    id: "R-54",
    requestKey: "R-54",
    asker: agentActor(goal.asker),
    age: goal.age,
    openedFrom: "Claude Code",
    target: scopedTarget(goal.target),
    claim:
      "Use the signed interview notes so the check names the evidence reviewers should compare.",
    subject: {
      kind: "goal-change",
      title: "Approve a change to a goal check?",
      confirm: "Approve check change",
      declineTitle: "Decline the check change?",
      consequence: "Tide gets your decision at its next call.",
      proposalId: "R-54",
      boundVersion: 1,
      termsVersion: 2,
      decisions: [
        stepUpAction("approve_goal", "Approve check change", {
          goal: goalId,
          version: 1,
        }),
        stepUpAction("decline_goal", "Decline the check change", {
          goal: goalId,
        }),
      ],
      review: {
        kind: "goal",
        change: {
          id: "R-54",
          title: "Approve a change to a goal check?",
          proposed_by: {
            agent: {
              id: required(agent(goal.asker), goal.asker).id,
              name: goal.asker,
              vendor: {
                name: required(agent(goal.asker), goal.asker).vendor,
                strength: "declared",
              },
            },
            for: { id: world.me.person, name: world.me.name },
            at: "2026-11-25T10:42:00Z",
          },
          version: 1,
          rationale:
            "Use the signed interview notes so the check names the evidence reviewers should compare.",
          fields: [
            {
              field: "C-2",
              before: required(
                achievement.checks.find(({ key }) => key === "C-2"),
                "C-2",
              ).text,
              after: "Every published quote matches the signed interview notes",
              tag: null,
            },
          ],
          effects: ["C-2’s wording changes, so Tide’s pass on it clears."],
          preview: {
            health: null,
            reason: "Check wording changed.",
            checks: [{ key: "C-2", state: "not_checked" }],
          },
        },
      },
    },
  },
} satisfies Record<string, StepUpRequest>;

const resultSubject = stepUpRecords.result.subject;
export const stepUpResultAgentGone: StepUpRequest = {
  ...stepUpRecords.result,
  subject: {
    ...resultSubject,
    result: {
      ...resultSubject.result,
      task: {
        ...resultSubject.result.task,
        agent_active: false,
        sponsor_can_rework: false,
      },
    },
  },
};

export const stepUpQuestion: StepUpQuestion = {
  id: relayedRequest.id,
  namespace: world.org.slug,
  version: relayedRequest.submittedVersion ?? 1,
  requestKey: relayedRequest.id,
  asker: agentActor(relayedRequest.asker),
  age: relayedRequest.age,
  target: scopedTarget(relayedRequest.target),
  title: relayedRequest.question,
  options: required(relayedRequest.options, relayedRequest.id),
};

const resolved = required(
  resolvedToday.find(({ request }) => request.id === stepUpQuestion.id),
  stepUpQuestion.id,
);
const relayer = required(resolved.relayedBy, stepUpQuestion.id);
const relayAgent = required(agent(relayer), relayer);
const relayTime = new Date(Date.UTC(2026, 10, 25, 15, -resolved.minutes));

export const stepUpRelay: Relay = {
  actor: stepUpActor,
  decisionId: `${stepUpQuestion.id}:relay`,
  agent: {
    ...agentActor(relayer),
    bareName: relayAgent.name,
    name: agentName(
      englishTranslator,
      relayAgent.name,
      { id: relayAgent.sponsorId, name: relayAgent.sponsor },
      world.me.personal,
    ),
  },
  time: new Intl.DateTimeFormat("en-US", {
    hour: "numeric",
    minute: "2-digit",
    timeZone: "UTC",
  }).format(relayTime),
  dateTime: relayTime.toISOString(),
  reply: required(resolved.reply, stepUpQuestion.id),
  reading: resolved.answer,
};

export function stepUpReceipt(
  request: StepUpRequest,
  title: string,
  detail?: string,
) {
  return {
    title,
    actor: stepUpActor,
    channel: stepUpChannel(englishTranslator, request.openedFrom),
    time: "10:42 AM",
    detail,
  };
}

export function ownAgentStepUp(
  approval: OwnAgentApproval,
  namespace: string,
  namespaceTitle: string,
): StepUpRequest {
  const { asker } = approval;
  return {
    id: approval.id,
    requestKey: approval.requestKey,
    asker: { kind: "agent", ...asker },
    age: approval.age,
    openedFrom: "Claude Code",
    namespace,
    target: {
      title: namespaceTitle,
      href: routePath("namespace", { namespace }),
    },
    subject: { kind: "own-agent", approval },
  };
}

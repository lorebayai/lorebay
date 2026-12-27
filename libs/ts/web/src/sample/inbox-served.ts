import { englishTranslator } from "./translator";
import type { z } from "zod";
import { world } from "@lorebay/ui/story-data";
import { listInbox } from "../api/notifications";
import { getInboxRequest, listInboxRequests } from "../api/requests";
import { requests as inboxRequests } from "./inbox";
// eslint-disable-next-line no-restricted-imports -- Story fixture runs the page's projection over sample data.
import {
  requestRowActivity,
  resolutionOutcome,
  requestView,
  updateRowActivity,
} from "../next/pages/inbox-projection";

const answeredAt = "2026-11-25T14:48:00.000Z";
const askedAt = "2026-11-25T14:40:00.000Z";
const reader = {
  id: "019ba8d1-c480-7c12-82c9-001970990001",
  name: world.me.name,
};
const agent = { id: "019ba8d1-c480-7c12-82c9-001970990002", name: "Lark" };
const request = {
  id: "019ba8d1-c480-7c12-82c9-001970990003",
  key: "R-58",
};
const decision = "019ba8d1-c480-7c12-82c9-001970990004";
const option = {
  id: "019ba8d1-c480-7c12-82c9-001970990005",
  label: "Tuesday morning",
};
const attribution = `relayed by ${agent.name}, which raised ${request.key}`;

/** A question answered in chat, as the server sends it once the agent records the answer. */
const relayedAnswer = {
  ...request,
  state: "resolved",
  kind: "question",
  verb: "answer",
  space: {
    id: "019ba8d1-c480-7c12-82c9-001970990006",
    slug: "crew",
    name: "Crew launch",
  },
  asker: { kind: "agent", ...agent, sponsor: reader },
  waits_on: reader,
  target: null,
  task: null,
  asked_at: askedAt,
  due: null,
  blocking: false,
  holds_up: [],
  words: {
    question: "Which day should the launch email go out?",
    options: [{ ...option, recommended: true }],
  },
  fold: null,
  agent_open_count: null,
  hold: null,
  acknowledged: null,
  hand_offs: [],
  held_space_detail: null,
  already_holds: null,
  receipts: { picked_up_at: null, addressed: null },
  requested_by: reader.name,
  requester_agent_name: agent.name,
  proposals: [],
  decisions: [],
  resolution: {
    by: reader,
    resolved_at: answeredAt,
    channel: "in chat, relayed by Lark (Claude)",
    decision: "answer_request",
    outcome: option.label,
    version: 1,
    bound: { version: 1 },
    relay: {
      agent,
      sponsor: reader,
      vendor: { code: "claude", name: "Claude", strength: "declared" },
      sign_in: {
        id: "019ba8d1-c480-7c12-82c9-001970990007",
        tool: { name: "Claude Code", version: null },
      },
      quote: "Send it Tuesday, before the webinar.",
      mapped_option: option,
      attribution,
    },
    not_me: {
      state: "available",
      operation: "not_me_request",
      request,
      decision,
      mode: "hold",
    },
  },
} satisfies z.input<typeof getInboxRequest.answer>;

export const relayedAnswerId = request.id;

export function relayedAnswerActivity() {
  getInboxRequest.answer.parse(relayedAnswer);
  const [row] = listInboxRequests.answer.parse({
    as_of: answeredAt,
    items: [{ ...relayedAnswer, position: request.id }],
    next_cursor: null,
  }).items;
  if (!row) throw new Error("The All list left out the served relayed answer");
  const now = Date.parse(answeredAt) + 12 * 60_000;
  const scope = {
    namespace: world.org.slug,
    namespaceId: "019ba8d1-c480-7c12-82c9-001970990008",
    viewer: reader.id,
  };
  const view = requestView(englishTranslator, "en", row, scope, now);
  // The story frame keys its spaces by slug.
  const target = { ...view.target, spaceId: "crew" };
  return requestRowActivity(
    row,
    { ...view, target },
    now,
    true,
    resolutionOutcome(englishTranslator, row, reader.id),
    englishTranslator,
  );
}

const voidedRequest = {
  id: "019ba8d1-c480-7c12-82c9-001970990013",
  key: "R-59",
};
const voidedDecision = "019ba8d1-c480-7c12-82c9-001970990014";
const voidedTask = {
  task_id: "019ba8d1-c480-7c12-82c9-001970990015",
  key: "T-65",
  state: "done",
  title: "Crew FAQ and emails",
};
const voidedAttribution = `relayed by ${agent.name}, which made ${voidedTask.key}`;

/** A relayed verdict that its sponsor took back, kept resolved by another verdict. */
const relayedTakenBackVerdict = {
  ...voidedRequest,
  state: "resolved",
  kind: "result",
  verb: "review",
  space: relayedAnswer.space,
  asker: { kind: "agent", ...agent, sponsor: reader },
  waits_on: reader,
  target: {
    id: voidedTask.task_id,
    key: voidedTask.key,
    kind: "task",
    title: voidedTask.title,
    version: 1,
  },
  task: voidedTask,
  asked_at: askedAt,
  due: null,
  blocking: false,
  holds_up: [],
  words: {
    version: 1,
    headline: "Updated the Crew FAQ and draft launch email.",
  },
  fold: null,
  agent_open_count: null,
  hold: null,
  acknowledged: null,
  hand_offs: [],
  held_space_detail: null,
  already_holds: null,
  receipts: { picked_up_at: null, addressed: null },
  requested_by: reader.name,
  requester_agent_name: agent.name,
  proposals: [],
  decisions: [],
  resolution: {
    by: reader,
    resolved_at: answeredAt,
    channel: `in chat, relayed by ${agent.name} (Claude)`,
    decision: "accept_task",
    outcome: `accepted v1 by ${reader.name} · taken back by ${reader.name} (Not me)`,
    outcome_names_take_back: true,
    version: 1,
    bound: { task: voidedTask.task_id, version: 1 },
    relay: {
      agent,
      sponsor: reader,
      vendor: { code: "claude", name: "Claude", strength: "declared" },
      sign_in: {
        id: "019ba8d1-c480-7c12-82c9-001970990017",
        tool: { name: "Claude Code", version: null },
      },
      quote: "The tone is right, ship it.",
      mapped_option: null,
      attribution: voidedAttribution,
    },
    not_me: {
      state: "voided",
      operation: "not_me_request",
      request: voidedRequest,
      decision: voidedDecision,
      mode: "preview",
      voided_by: reader,
    },
  },
} satisfies z.input<typeof getInboxRequest.answer>;

export const relayedTakenBackVerdictId = voidedRequest.id;

export function relayedTakenBackVerdictActivity() {
  getInboxRequest.answer.parse(relayedTakenBackVerdict);
  const [row] = listInboxRequests.answer.parse({
    as_of: answeredAt,
    items: [{ ...relayedTakenBackVerdict, position: voidedRequest.id }],
    next_cursor: null,
  }).items;
  if (!row)
    throw new Error("The All list left out the served taken-back verdict");
  const now = Date.parse(answeredAt) + 12 * 60_000;
  const scope = {
    namespace: world.org.slug,
    namespaceId: "019ba8d1-c480-7c12-82c9-001970990008",
    viewer: reader.id,
  };
  const view = requestView(englishTranslator, "en", row, scope, now);
  const target = { ...view.target, spaceId: "crew" };
  return requestRowActivity(
    row,
    { ...view, target },
    now,
    false,
    resolutionOutcome(englishTranslator, row, reader.id),
    englishTranslator,
  );
}

const otherSponsor = world.people.find(({ id }) => id === "priya");
if (!otherSponsor) throw new Error("Expected a request sponsor");

const updateSpace = world.spaces.find(({ id }) => id === "crew");
const updateTask = world.tasks.find(
  ({ id }) => id === "task-demo-crew-launch-preview",
);
if (!updateSpace || !updateTask)
  throw new Error("Expected the sample task and its space");

const otherAgentUpdate = {
  id: "another-person-result",
  kind: "result",
  label: "Result",
  text: `${otherSponsor.name}'s ${agent.name} delivered a result · ${updateSpace.name}`,
  occurred_at: answeredAt,
  account: false,
  org: null,
  space: { id: updateSpace.id, slug: updateSpace.id, name: updateSpace.name },
  agent: { ...agent, sponsor: otherSponsor },
  record_id: updateTask.id,
  record_key: updateTask.key,
  record_title: updateTask.title,
  short_link: null,
  position: "another-person-result",
  read: false,
} satisfies z.input<typeof listInbox.answer>["items"][number];

export const otherAgentUpdateTitle = updateTask.title;

export function otherAgentUpdateActivity() {
  const update = listInbox.answer.shape.items.element.parse(otherAgentUpdate);
  return updateRowActivity(
    update,
    Date.parse(answeredAt),
    englishTranslator,
    reader.id,
  );
}

export const taskQuestionAskers = {
  title: voidedTask.title,
  agent: agent.name,
  sponsor: otherSponsor.name,
};

export function taskRequestActivities() {
  const base = {
    ...relayedAnswer,
    state: "open" as const,
    resolution: null,
    task: voidedTask,
    target: relayedTakenBackVerdict.target,
  };
  const items = [
    { ...base, asked_at: "2026-11-25T14:55:00.000Z" },
    {
      ...base,
      id: "019ba8d1-c480-7c12-82c9-001970990021",
      asked_at: "2026-11-25T14:54:00.000Z",
      asker: {
        ...base.asker,
        id: "019ba8d1-c480-7c12-82c9-001970990022",
        sponsor: {
          id: "019ba8d1-c480-7c12-82c9-001970990023",
          name: taskQuestionAskers.sponsor,
        },
      },
      words: { ...base.words, question: inboxRequests[0].question },
    },
    {
      ...base,
      id: "019ba8d1-c480-7c12-82c9-001970990024",
      state: "resolved",
      kind: "approval",
      verb: "approve",
      words: { action: relayedTakenBackVerdict.words.headline, values: [] },
      resolution: {
        ...relayedAnswer.resolution,
        resolved_at: "2026-11-25T14:53:00.000Z",
        decision: "approve_request",
        outcome: "Approved",
        outcome_bare: true,
        relay: null,
        not_me: null,
      },
    },
    {
      ...base,
      id: "019ba8d1-c480-7c12-82c9-001970990025",
      asked_at: "2026-11-25T14:52:00.000Z",
      kind: "proposal",
      verb: "review",
      target: null,
      words: null,
      proposals: world.tasks.slice(0, 2),
    },
    {
      ...relayedTakenBackVerdict,
      id: "019ba8d1-c480-7c12-82c9-001970990026",
      key: "R-60",
      words: { version: 1, headline: "Prepared a new Crew FAQ layout." },
      resolution: {
        ...relayedTakenBackVerdict.resolution,
        decision: "decline_task",
        outcome: `declined: wrong approach · taken back by ${reader.name} (Not me)`,
        result_decline_detail: `wrong approach · taken back by ${reader.name} (Not me)`,
        relay: {
          ...relayedTakenBackVerdict.resolution.relay,
          quote: "This approach will not work.",
        },
        not_me: {
          ...relayedTakenBackVerdict.resolution.not_me,
          request: { id: "019ba8d1-c480-7c12-82c9-001970990026", key: "R-60" },
        },
      },
    },
  ];
  const parsed = listInboxRequests.answer.parse({
    as_of: "2026-11-25T15:00:00.000Z",
    items: items.map((item) => ({ ...item, position: item.id })),
    next_cursor: null,
  });
  const now = Date.parse(parsed.as_of);
  const scope = {
    namespace: world.org.slug,
    namespaceId: relayedAnswer.space.id,
    viewer: reader.id,
  };
  return parsed.items.map((row) =>
    requestRowActivity(
      row,
      requestView(englishTranslator, "en", row, scope, now),
      now,
      false,
      resolutionOutcome(englishTranslator, row, reader.id),
      englishTranslator,
      reader.id,
    ),
  );
}

import { englishTranslator } from "./translator";
import type { z } from "zod";
import { world } from "@lorebay/ui/story-data";
import { getInboxRequest, listInboxRequests } from "../api/requests";
// eslint-disable-next-line no-restricted-imports -- Story fixture runs the page's projection over sample data.
import {
  requestRowActivity,
  resolutionOutcome,
  requestView,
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
    title: "Crew FAQ and emails",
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

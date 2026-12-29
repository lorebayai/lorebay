import { englishTranslator } from "./translator";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import type { AppFrameProps } from "../shell/app-frame";
import type { LinkNoticeViewProps } from "../shell/link-notice/link-notice-view";
import {
  newerChange,
  removedChange,
  serverChange,
} from "../tables/notice-change";
import { requestNotice, type RequestRead } from "../tables/request-notice";
import { sampleCounts, sharedFrame, spaceReaderFrame } from "./frame";
import { goalNow } from "./goal";
import { requiredFixture } from "./required-fixture";
import { sampleBases } from "./ways-in";

type NoticeFrame = Pick<
  AppFrameProps,
  "namespace" | "spaces" | "counts" | "spaceId"
>;

/** A link notice and the frame of the reader it's drawn for. */
export type LinkNoticeSample = LinkNoticeViewProps & { appFrame?: NoticeFrame };

const reader = requiredFixture(
  world.people.find(({ name }) => name === world.me.name),
  "the reader",
);
const readerId = "019ba8d1-c480-7cc7-98a6-cfa554416f72";
const dana = requiredFixture(
  world.people.find(({ id }) => id === "dana"),
  "Dana",
);
const ops = requiredFixture(
  world.spaces.find(({ id }) => id === "ops"),
  "the Ops space",
);
const crew = requiredFixture(
  world.spaces.find(({ id }) => id === "crew"),
  "the Crew launch space",
);
const opsFrameSpace = requiredFixture(
  sharedFrame.spaces.find(({ id }) => id === ops.id),
  "the Ops frame space",
);
const refundPolicy = requiredFixture(
  world.knowledge.find(({ id }) => id === "refund-policy"),
  "the refund policy entry",
);
const vendorList = requiredFixture(
  world.knowledge.find(({ id }) => id === "vendor-list"),
  "the vendor list entry",
);
const scout = requiredFixture(
  world.agents.find(({ id }) => id === "scout"),
  "Scout",
);
const opsRead = {
  id: "019ba8d1-c480-7a57-9d1e-3f8a2c7b5e14",
  slug: ops.id,
  name: ops.name,
};
const crewRead = {
  id: "019ba8d1-c480-7b6f-8a0d-c1e7f2b94a63",
  slug: crew.id,
  name: crew.name,
};
const spaceIds: ReadonlyMap<string, string> = new Map([
  ["research", "019ba8d1-c480-7c31-8b2f-5e86d4a9f270"],
  [opsRead.slug, opsRead.id],
  [crewRead.slug, crewRead.id],
]);
const rowanfieldSpaces = sharedFrame.spaces.map((space) => ({
  ...space,
  id: requiredFixture(spaceIds.get(space.id), `the ${space.name} space ID`),
}));
const rowanfieldFrame = {
  ...sharedFrame,
  spaces: rowanfieldSpaces,
  spaceId: undefined,
  counts: sampleCounts(sharedFrame.counts.waiting, rowanfieldSpaces),
};
const defaultSpaces = rowanfieldSpaces.map((space) => ({
  ...space,
  href: sampleBases.web + space.href,
  waiting: 0,
  changed: false,
}));

export const defaultNoticeFrame = {
  namespace: {
    ...sharedFrame.namespace,
    href: sampleBases.web + sharedFrame.namespace.href,
  },
  spaces: defaultSpaces,
  counts: sampleCounts(0, defaultSpaces),
} satisfies NoticeFrame;

const longOrg = world.worstCase.org;
const longSpaceRead = {
  id: "019ba8d1-c480-7d8e-b6a5-9e0d3c1f7b28",
  slug: "partner-refunds-outside-the-eu-before-the-holiday-cutoff",
  name: world.worstCase.spaceName,
};
const longFrameSpace = {
  ...opsFrameSpace,
  id: longSpaceRead.id,
  name: longSpaceRead.name,
  href: routePath("space", {
    namespace: longOrg.slug,
    space: longSpaceRead.slug,
  }),
  waiting: 0,
  changed: false,
  lead: false,
};

function readerFrame(
  space: string,
  lead: boolean,
  waiting: number,
): NoticeFrame {
  return {
    namespace: sharedFrame.namespace,
    spaceId: space,
    ...spaceReaderFrame(rowanfieldFrame, { space, lead, waiting }),
  };
}

function openSpace(namespace: string, space: { slug: string; name: string }) {
  return {
    href:
      sampleBases.web + routePath("space", { namespace, space: space.slug }),
    label: `Open ${space.name}`,
  };
}

const openInbox = {
  href: `${sampleBases.web}${routePath("inbox")}?namespace=${world.org.slug}`,
  label: "Open Inbox",
};

function proposalNotice(
  read: RequestRead & {
    key: string;
    space: NonNullable<RequestRead["space"]>;
  },
  appFrame: NoticeFrame,
  namespace = world.org.slug,
): LinkNoticeSample {
  return {
    ...requestNotice(englishTranslator, read, readerId),
    back: openSpace(namespace, read.space),
    address:
      sampleBases.web +
      routePath("request", {
        namespace,
        space: read.space.slug,
        key: read.key,
      }),
    frame: "shell",
    appFrame,
  };
}

const refundChange = {
  id: "019ba8d1-c480-7e21-9a4b-6c0d8e2f1a35",
  kind: "proposal",
  verb: "review",
  key: "R-20",
  status: "pending",
  space: opsRead,
  task: { key: "T-41" },
  requested_by: "Miles Carter",
  requester_agent_name: "Harbor",
  waits_on: { id: readerId, name: reader.name },
  target: {
    kind: "entry",
    key: "K-3",
    path: refundPolicy.path,
    title: refundPolicy.title,
  },
  proposals: [
    {
      decisions: [
        { operation: "approve_knowledge" },
        { operation: "decline_knowledge" },
      ],
    },
  ],
  decisions: [],
} satisfies RequestRead;

export const oneKnowledgeChange = proposalNotice(
  refundChange,
  readerFrame(opsRead.id, true, 1),
);

export const knowledgeBatch = proposalNotice(
  {
    id: "019ba8d1-c480-7a3e-8d1f-2b7c9e04a6d1",
    kind: "proposal",
    verb: "review",
    key: "R-21",
    status: "pending",
    space: crewRead,
    task: { key: "T-44" },
    requested_by: "Priya Nair",
    requester_agent_name: "Quill",
    waits_on: { id: "019ba8d1-c480-7c12-82c9-00197099da0a", name: dana.name },
    target: null,
    proposals: [
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
    ],
    decisions: [],
  },
  readerFrame(crewRead.id, crew.lead ?? false, 0),
);

export const unassignedKnowledgeBatch = proposalNotice(
  {
    id: "019ba8d1-c480-7b5c-9e2a-3c8d0f15b7e2",
    kind: "proposal",
    verb: "review",
    key: "R-22",
    status: "pending",
    space: crewRead,
    task: null,
    requested_by: "Priya Nair",
    requester_agent_name: "Quill",
    waits_on: null,
    target: null,
    proposals: [
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
    ],
    decisions: [],
  },
  readerFrame(crewRead.id, false, 0),
);

export const longKnowledgeChange = proposalNotice(
  {
    id: "019ba8d1-c480-7c6d-af3b-4d9e1026c8f3",
    kind: "proposal",
    verb: "review",
    key: "R-20",
    status: "pending",
    space: longSpaceRead,
    task: null,
    requested_by: "Priya Nair",
    requester_agent_name: world.worstCase.agent.name,
    waits_on: {
      id: "019ba8d1-c480-7efb-988e-ac65b4445de4",
      name: world.worstCase.long.name,
    },
    target: {
      kind: "entry",
      key: "K-9",
      title: "Partner orders shipped outside the EU before the holiday cutoff",
      path: "policies/refunds/partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff",
    },
    proposals: [
      {
        decisions: [
          { operation: "approve_knowledge" },
          { operation: "decline_knowledge" },
        ],
      },
    ],
    decisions: [],
  },
  {
    namespace: {
      id: "ns-long-org",
      name: longOrg.name,
      initial: longOrg.initial,
      href: routePath("namespace", { namespace: longOrg.slug }),
    },
    spaces: [longFrameSpace],
    counts: sampleCounts(0, [longFrameSpace]),
    spaceId: longFrameSpace.id,
  },
  longOrg.slug,
);

export const namespaceNotice = {
  object: {
    kind: "namespace",
    key: world.org.slug,
    title: world.org.name,
    host: new URL(sampleBases.web).host,
  },
  address:
    sampleBases.web + routePath("namespace", { namespace: world.org.slug }),
  frame: "shell",
  back: openInbox,
} satisfies LinkNoticeSample;

export const agentJoinRequest = proposalNotice(
  {
    id: "019ba8d1-c480-7d7e-b04c-5e0f2137d9a4",
    kind: "approval",
    verb: "approve",
    key: "R-42",
    status: "pending",
    space: opsRead,
    task: null,
    requested_by: scout.sponsor,
    requester_agent_name: scout.name,
    waits_on: { id: readerId, name: reader.name },
    target: {
      kind: "agent",
      key: null,
      path: "",
      title: scout.name,
    },
    words: {
      action: `${scout.name}'s request to work in ${opsRead.name}`,
    },
    proposals: [],
    decisions: [{ operation: "ok_agent" }, { operation: "decline_agent" }],
  },
  readerFrame(opsRead.id, true, 1),
);

const opsNotice = {
  object: { kind: "space", key: opsRead.slug, title: opsRead.name },
  back: openSpace(world.org.slug, opsRead),
} as const;

export const spaceNotice = {
  ...opsNotice,
  address:
    sampleBases.web +
    routePath("space_settings", {
      namespace: world.org.slug,
      space: opsRead.slug,
    }),
  frame: "shell",
  appFrame: readerFrame(opsRead.id, true, 0),
} satisfies LinkNoticeSample;

const joinedSpaces = defaultNoticeFrame.spaces.filter(
  ({ id }) => id !== opsRead.id,
);
export const openSpaceNotice = {
  ...opsNotice,
  address:
    sampleBases.web +
    routePath("space_settings", {
      namespace: world.org.slug,
      space: opsRead.slug,
    }),
  frame: "shell",
  membershipRequired: true,
  appFrame: {
    ...defaultNoticeFrame,
    spaces: joinedSpaces,
    counts: sampleCounts(0, joinedSpaces),
    spaceId: undefined,
  },
} satisfies LinkNoticeSample;

export const startPage = {
  ...namespaceNotice,
  frame: "standalone",
  back: {
    href: namespaceNotice.address,
    label: `Open ${world.org.name}`,
  },
} satisfies LinkNoticeSample;

export const noObject = {
  address: sampleBases.web + routePath("step_up_link", { token: "b7Qm2xK9tR" }),
  frame: "standalone",
  back: openInbox,
} satisfies LinkNoticeSample;

export const goalShortLink = {
  object: {
    kind: "goal",
    key: "G-1",
    title: requiredFixture(world.goals[0], "the first goal").name,
    space: crewRead.name,
  },
  address: sampleBases.web + routePath("goal_link", { token: "b7Qm2xK9tR" }),
  frame: "standalone",
  back: openSpace(world.org.slug, crewRead),
} satisfies LinkNoticeSample;

function knowledgeAddress(
  namespace: string,
  space: string,
  path: string,
  query = "",
): string {
  return (
    sampleBases.web + routePath("knowledge", { namespace, space, path }) + query
  );
}

export const removedEntry = {
  object: {
    kind: "knowledge",
    key: "K-7",
    title: vendorList.title,
    space: opsRead.name,
  },
  change: removedChange(
    englishTranslator,
    "en",
    dana.name,
    "2026-11-19T10:00:00Z",
    "UTC",
    goalNow,
  ),
  address: knowledgeAddress(world.org.slug, opsRead.slug, vendorList.path),
  frame: "shell",
  back: openSpace(world.org.slug, opsRead),
  appFrame: readerFrame(opsRead.id, true, 0),
} satisfies LinkNoticeSample;

export const longRemovedEntry = {
  object: {
    kind: "knowledge",
    key: "K-9",
    title: "Partner orders shipped outside the EU before the holiday cutoff",
    space: longSpaceRead.name,
  },
  change: removedChange(
    englishTranslator,
    "en",
    world.worstCase.long.name,
    "2025-12-19T10:00:00Z",
    "UTC",
    goalNow,
  ),
  address: knowledgeAddress(
    longOrg.slug,
    longSpaceRead.slug,
    "policies/refunds/partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff",
  ),
  frame: "shell",
  back: openSpace(longOrg.slug, longSpaceRead),
  appFrame: longKnowledgeChange.appFrame,
} satisfies LinkNoticeSample;

export const earlierVersion = {
  object: {
    kind: "knowledge",
    key: "K-3",
    title: refundPolicy.title,
    space: opsRead.name,
  },
  change: newerChange(englishTranslator, 5, 2),
  address: knowledgeAddress(
    world.org.slug,
    opsRead.slug,
    refundPolicy.path,
    "?r=2",
  ),
  frame: "shell",
  back: openSpace(world.org.slug, opsRead),
  appFrame: readerFrame(opsRead.id, true, 0),
} satisfies LinkNoticeSample;

export const movedEntry = {
  object: {
    kind: "knowledge",
    key: "K-3",
    title: refundPolicy.title,
    space: opsRead.name,
  },
  change: serverChange(`This entry moved to ${refundPolicy.path}.`),
  address: knowledgeAddress(world.org.slug, opsRead.slug, "policies/refunds"),
  frame: "shell",
  back: openSpace(world.org.slug, opsRead),
  appFrame: readerFrame(opsRead.id, true, 0),
} satisfies LinkNoticeSample;

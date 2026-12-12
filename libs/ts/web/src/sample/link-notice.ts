import { world } from "@lorebay/ui/story-data";
import { routePath } from "../routes";
import type { AppFrameProps } from "../shell/app-frame";
import type { LinkNoticeViewProps } from "../shell/link-notice/link-notice-view";
import { requestCommands } from "../tables/request-commands";
import { knowledgeProposalName } from "../tables/request-name";
import { sampleCounts, sharedFrame, spaceReaderFrame } from "./frame";
import { requiredFixture } from "./required-fixture";
import { sampleBases } from "./ways-in";

type NoticeFrame = Pick<
  AppFrameProps,
  "namespace" | "spaces" | "counts" | "spaceId"
>;

/** A link notice and the frame of the reader it's drawn for. */
export type LinkNoticeSample = LinkNoticeViewProps & { appFrame?: NoticeFrame };

type ProposalRead = {
  kind: string;
  key: string;
  status: string;
  space: { id: string; slug: string; name: string };
  task: { key: string } | null;
  requested_by: string;
  requester_agent_name: string | null;
  waits_on: { id: string; name: string } | null;
  target: { kind: string; path: string } | null;
  proposals: readonly { decisions: readonly string[] }[];
};

const knowledgeOperations: ReadonlyMap<string, string> = new Map([
  ["approve", "approve_knowledge"],
  ["decline", "decline_knowledge"],
]);

const reader = requiredFixture(
  world.people.find(({ name }) => name === world.me.name),
  "the reader",
);
const readerId = "6ef449ac-5cef-4cc7-98a6-cfa554416f72";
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
const opsRead = {
  id: "0b9e6f52-6c1d-4a57-9d1e-3f8a2c7b5e14",
  slug: ops.id,
  name: ops.name,
};
const crewRead = {
  id: "5d2a7c18-93e4-4b6f-8a0d-c1e7f2b94a63",
  slug: crew.id,
  name: crew.name,
};
const longOrg = world.worstCase.org;
const longSpaceRead = {
  id: "a7c3e901-4f2b-4d8e-b6a5-9e0d3c1f7b28",
  slug: "partner-refunds-outside-the-eu-before-the-holiday-cutoff",
  name: world.worstCase.spaceName,
};
const longFrameSpace = {
  ...opsFrameSpace,
  id: longSpaceRead.slug,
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
    ...spaceReaderFrame(sharedFrame, { space, lead, waiting }),
  };
}

function proposalNotice(
  read: ProposalRead,
  appFrame: NoticeFrame,
  namespace = world.org.slug,
): LinkNoticeSample {
  const [proposal] = read.proposals;
  return {
    object: {
      kind: "request",
      key: read.key,
      title: knowledgeProposalName(read),
      space: read.space.name,
      waitsOn:
        read.status === "pending" && read.waits_on
          ? { name: read.waits_on.name, you: read.waits_on.id === readerId }
          : undefined,
    },
    address:
      sampleBases.web +
      routePath("request", {
        namespace,
        space: read.space.slug,
        key: read.key,
      }),
    decide:
      read.target && proposal
        ? requestCommands(
            {
              kind: read.kind,
              target: read.target,
              decisions: proposal.decisions.flatMap((decision) => {
                const operation = knowledgeOperations.get(decision);
                return operation ? [{ operation }] : [];
              }),
            },
            read.key,
            `${namespace}/${read.space.slug}`,
          )
        : undefined,
    frame: "shell",
    appFrame,
  };
}

export const oneKnowledgeChange = proposalNotice(
  {
    kind: "proposal",
    key: "R-20",
    status: "pending",
    space: opsRead,
    task: { key: "T-41" },
    requested_by: "Miles Carter",
    requester_agent_name: "Harbor",
    waits_on: { id: readerId, name: reader.name },
    target: { kind: "entry", path: refundPolicy.path },
    proposals: [{ decisions: ["approve", "decline"] }],
  },
  readerFrame(ops.id, true, 1),
);

export const knowledgeBatch = proposalNotice(
  {
    kind: "proposal",
    key: "R-21",
    status: "pending",
    space: crewRead,
    task: { key: "T-44" },
    requested_by: "Priya Nair",
    requester_agent_name: "Quill",
    waits_on: { id: "a036c215-fce5-4c12-82c9-00197099da0a", name: dana.name },
    target: null,
    proposals: [
      { decisions: ["approve", "decline"] },
      { decisions: ["approve", "decline"] },
      { decisions: ["approve", "decline"] },
    ],
  },
  readerFrame(crew.id, crew.lead ?? false, 0),
);

export const unassignedKnowledgeBatch = proposalNotice(
  {
    kind: "proposal",
    key: "R-22",
    status: "pending",
    space: crewRead,
    task: null,
    requested_by: "Priya Nair",
    requester_agent_name: "Quill",
    waits_on: null,
    target: null,
    proposals: [
      { decisions: ["approve", "decline"] },
      { decisions: ["approve", "decline"] },
    ],
  },
  readerFrame(crew.id, false, 0),
);

export const longKnowledgeChange = proposalNotice(
  {
    kind: "proposal",
    key: "R-20",
    status: "pending",
    space: longSpaceRead,
    task: null,
    requested_by: "Priya Nair",
    requester_agent_name: world.worstCase.agent.name,
    waits_on: {
      id: "1cf75010-cddf-4efb-988e-ac65b4445de4",
      name: world.worstCase.long.name,
    },
    target: {
      kind: "entry",
      path: "policies/refunds/partner-orders-shipped-outside-the-eu-before-the-holiday-cutoff",
    },
    proposals: [{ decisions: ["approve", "decline"] }],
  },
  {
    namespace: {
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
} satisfies LinkNoticeSample;

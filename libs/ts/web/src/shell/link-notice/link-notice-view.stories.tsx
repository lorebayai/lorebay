import { expect, waitFor } from "storybook/test";
import { everySurface } from "../../sample/frame";
import { refuseClipboard } from "../../sample/story-clipboard";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { routePath } from "../../routes";
import {
  agentJoinRequest,
  defaultNoticeFrame,
  earlierVersion,
  knowledgeBatch,
  longKnowledgeChange,
  longRemovedEntry,
  namespaceNotice,
  noObject,
  oneKnowledgeChange,
  openSpaceNotice,
  removedEntry,
  requestShortLink,
  reversingShortLink,
  spaceWithJoin,
  startPage,
  unassignedKnowledgeBatch,
  type LinkNoticeSample,
} from "../../sample/link-notice";
import { requiredFixture } from "../../sample/required-fixture";
import { sampleBases } from "../../sample/ways-in";
import { quoteCliArgument } from "../../tables/request-commands";
import { AppFrame } from "../app-frame";
import { LinkNoticeView } from "./link-notice-view";

const namespaceSurfaces = new Set(
  [...everySurface].filter((surface) => surface !== "namespace_page"),
);
const requestSurfaces = new Set(
  [...everySurface].filter((surface) => surface !== "focused_view"),
);

const meta = {
  title: "Shell/Link notice",
  component: LinkNoticeView,
  parameters: { layout: "fullscreen" },
  render: ({ appFrame, ...args }) => {
    const notice = <LinkNoticeView {...args} />;
    if (args.frame === "standalone") return notice;
    const activeSpace = defaultNoticeFrame.spaces.find(
      ({ name }) => name === args.object?.space,
    );
    const kind = args.object?.kind;
    const released =
      kind === "namespace"
        ? namespaceSurfaces
        : kind === "request"
          ? requestSurfaces
          : everySurface;
    return (
      <AppFrame
        released={released}
        viewer={world.me}
        area="spaces"
        {...defaultNoticeFrame}
        spaceId={activeSpace?.id}
        {...appFrame}
        section={kind === "task" ? "tasks" : undefined}
        singleKeyShortcuts={false}
        hideDesktopHeader
        onNavigate={() => undefined}
        onSignOut={() => undefined}
      >
        {notice}
      </AppFrame>
    );
  },
} satisfies Meta<LinkNoticeSample>;

export default meta;
type Story = StoryObj<typeof meta>;

const [task] = world.tasks;
const [, ops] = world.spaces;
if (!task || !ops) {
  throw new Error("Link notice stories require the task and space records.");
}
const namespace = world.org.slug;
const origin = sampleBases.web;
const decisionArgs = oneKnowledgeChange;
const decisionCommands = requiredFixture(
  decisionArgs.decide,
  "the review commands",
).commands;

export const Task: Story = {
  name: "Link notice for a task",
  args: {
    object: { kind: "task", key: task.key, title: task.title, space: ops.name },
    address:
      origin +
      routePath("task", { namespace, space: task.space, key: task.key }),
    frame: "shell",
  },
};

export const DecidableRequest: Story = {
  name: "Link notice for a request you may decide",
  args: decisionArgs,
};

export const KnowledgeBatch: Story = {
  name: "Link notice for a batch of Knowledge changes",
  args: knowledgeBatch,
};

export const RequestOnTaskPage: Story = {
  name: "Link notice for another task’s request",
  args: {
    ...knowledgeBatch,
    address:
      origin +
      routePath("task", { namespace, space: "crew", key: "T-22" }) +
      "?request=R-21",
  },
};

export const UnassignedKnowledgeBatch: Story = {
  name: "Link notice for an unassigned batch",
  args: unassignedKnowledgeBatch,
};

export const Space: Story = {
  name: "Link notice for a space",
  args: spaceWithJoin,
};

export const OpenSpace: Story = {
  name: "Link notice for an Open space you can join",
  args: openSpaceNotice,
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("You're not in this space yet."),
    ).toBeVisible();
    await expect(
      canvas.getByText("To join it, use the Lorebay CLI:"),
    ).toBeVisible();
    await expect(
      canvas.queryByText(/Read it through your agent/),
    ).not.toBeInTheDocument();
  },
};

export const OpenSpacePhone: Story = {
  ...OpenSpace,
  name: "Link notice for an Open space you can join on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AgentJoinRequest: Story = {
  name: "Link notice for an agent's join request",
  args: agentJoinRequest,
};

export const StartPage: Story = {
  name: "Link notice for the start page",
  args: startPage,
};

export const StartPagePhone: Story = {
  ...StartPage,
  name: "Link notice for the start page on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoObject: Story = {
  name: "Link notice for an address with no object",
  args: noObject,
};

export const NoObjectPhone: Story = {
  ...NoObject,
  name: "Link notice for an address with no object on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RequestShortLink: Story = {
  name: "Link notice for a request's short link",
  args: requestShortLink,
};

export const RequestShortLinkPhone: Story = {
  ...RequestShortLink,
  name: "Link notice for a request's short link on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReversingProposal: Story = {
  name: "Link notice for a reversing proposal",
  args: reversingShortLink,
};

export const ReversingProposalPhone: Story = {
  ...ReversingProposal,
  name: "Link notice for a reversing proposal on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RemovedEntry: Story = {
  name: "Link notice for a removed entry",
  args: removedEntry,
};

export const LongRemovedEntry: Story = {
  name: "A removed entry with long names",
  args: longRemovedEntry,
};

export const EarlierVersion: Story = {
  name: "Link notice for an earlier version",
  args: earlierVersion,
};

export const Namespace: Story = {
  name: "Link notice for a namespace",
  args: namespaceNotice,
};

export const Phone: Story = {
  name: "Link notice on a phone",
  args: decisionArgs,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadCommandCopyRefused: Story = {
  ...Task,
  name: "Read command copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const command = `lorebay open ${quoteCliArgument(
      origin +
        routePath("task", {
          namespace,
          space: task.space,
          key: task.key,
        }),
    )}`;
    const control = await canvas.findByRole("button", {
      name: "Copy the command",
    });
    await userEvent.click(control);
    await waitFor(async () => {
      await expect(control).toHaveAttribute("data-copy-state", "failed");
      await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        command,
      );
    });
  },
};

export const DecisionCommandCopyRefused: Story = {
  ...DecidableRequest,
  name: "Decision command copy refused",
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const controls = await canvas.findAllByRole("button", {
      name: "Copy the command",
    });
    await expect(controls).toHaveLength(1 + decisionCommands.length);
    for (const [index, command] of decisionCommands.entries()) {
      const control = controls[index + 1];
      if (!control)
        throw new Error("Missing the decision command’s copy control.");
      await userEvent.click(control);
      await waitFor(async () => {
        await expect(control).toHaveAttribute("data-copy-state", "failed");
        await expect(
          canvasElement.ownerDocument.getSelection()?.toString(),
        ).toBe(command);
      });
    }
  },
};

export const LongTitleAndAddress: Story = {
  name: "A long title and address",
  args: longKnowledgeChange,
};

export const LongTitleAndAddressPhone: Story = {
  name: "A long title and address on a phone",
  args: longKnowledgeChange,
  globals: { viewport: { value: "phone", isRotated: false } },
};

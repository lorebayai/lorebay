import { expect, waitFor } from "storybook/test";
import { everySurface, sharedFrame } from "../../sample/frame";
import { refuseClipboard } from "../../sample/story-clipboard";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { routePath } from "../../routes";
import {
  agentJoinRequest,
  defaultNoticeFrame,
  earlierVersion,
  goalShortLink,
  knowledgeBatch,
  longKnowledgeChange,
  longRemovedEntry,
  movedEntry,
  namespaceNotice,
  noObject,
  oneKnowledgeChange,
  openSpaceNotice,
  removedEntry,
  spaceNotice,
  startPage,
  unassignedKnowledgeBatch,
  type LinkNoticeSample,
} from "../../sample/link-notice";
import { sampleBases } from "../../sample/ways-in";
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
        rail={sharedFrame.rail}
        searchGroups={sharedFrame.searchGroups}
        onSearchSelect={() => undefined}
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

export const Task: Story = {
  name: "Link notice for a task",
  args: {
    object: { kind: "task", key: task.key, title: task.title, space: ops.name },
    address:
      origin +
      routePath("task", { namespace, space: task.space, key: task.key }),
    frame: "shell",
    back: {
      href: origin + routePath("space", { namespace, space: task.space }),
      label: `Open ${ops.name}`,
    },
  },
};

export const AttachedFile: Story = {
  name: "Link notice for a file on a check",
  args: {
    ...Task.args,
    object: {
      kind: "file",
      key: "F-12",
      title: "sign-off.pdf",
      space: ops.name,
      attachedTo: { title: "Cut vendor payment errors", proposed: false },
    },
    address:
      origin +
      routePath("file", { namespace, space: task.space, path: "F-12" }),
  },
};

export const AttachedFilePhone: Story = {
  ...AttachedFile,
  name: "Link notice for a file on a check on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Request: Story = {
  name: "Link notice for a request",
  args: oneKnowledgeChange,
};

export const KnowledgeBatch: Story = {
  name: "Link notice for a batch of Knowledge changes",
  args: knowledgeBatch,
};

export const UnassignedKnowledgeBatch: Story = {
  name: "Link notice for an unassigned batch",
  args: unassignedKnowledgeBatch,
};

export const Space: Story = {
  name: "Link notice for a space",
  args: spaceNotice,
};

export const OpenSpace: Story = {
  name: "Link notice for an Open space you can join",
  args: openSpaceNotice,
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("You’re not in this space yet."),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "Copy prompt" }),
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

export const GoalShortLink: Story = {
  name: "Link notice for a goal's short link",
  args: goalShortLink,
};

export const GoalShortLinkPhone: Story = {
  ...GoalShortLink,
  name: "Link notice for a goal's short link on a phone",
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

export const MovedEntry: Story = {
  name: "Link notice for a moved entry",
  args: movedEntry,
};

export const MovedEntryPhone: Story = {
  ...MovedEntry,
  name: "Link notice for a moved entry on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Namespace: Story = {
  name: "Link notice for a namespace",
  args: namespaceNotice,
};

export const Phone: Story = {
  ...Task,
  name: "Link notice on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CopyRefused: Story = {
  ...Task,
  name: "Copying the sentence refused",
  beforeEach: refuseClipboard,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const address = new URL(
      origin +
        routePath("task", { namespace, space: task.space, key: task.key }),
    );
    const control = await canvas.findByRole("button", { name: "Copy prompt" });
    await userEvent.click(control);
    await waitFor(async () => {
      await expect(control).toHaveAttribute("data-copy-state", "failed");
      await expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        `Show me what’s at ${address.host}${address.pathname}`,
      );
    });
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

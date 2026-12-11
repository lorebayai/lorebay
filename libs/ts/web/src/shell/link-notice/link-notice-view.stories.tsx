import { expect, waitFor } from "storybook/test";
import { everySurface } from "../../sample/frame";
import { refuseClipboard } from "../../sample/story-clipboard";
import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { routePath } from "../../routes";
import {
  quoteCliArgument,
  requestCommands,
} from "../../tables/request-commands";
import { AppFrame } from "../app-frame";
import { LinkNoticeView, type LinkNoticeViewProps } from "./link-notice-view";

const meta = {
  title: "Shell/Link notice",
  component: LinkNoticeView,
  parameters: { layout: "fullscreen" },
  render: (args) => {
    const notice = <LinkNoticeView {...args} />;
    if (args.frame === "standalone") return notice;
    const activeSpace = storySpaces.find(
      ({ name }) => name === args.object?.space,
    );
    return (
      <AppFrame
        released={everySurface}
        namespace={{
          name: world.org.name,
          initial: world.org.initial,
          href: origin + routePath("namespace", { namespace }),
        }}
        viewer={world.me}
        area="spaces"
        counts={{ unread: 0, waiting: 0, spaces: {} }}
        spaces={storySpaces}
        spaceId={activeSpace?.id}
        section={args.object?.kind === "task" ? "tasks" : undefined}
        singleKeyShortcuts={false}
        hideDesktopHeader
        onNavigate={() => undefined}
        onSignOut={() => undefined}
      >
        {notice}
      </AppFrame>
    );
  },
} satisfies Meta<typeof LinkNoticeView>;

export default meta;
type Story = StoryObj<typeof meta>;

const [task, approvalTask] = world.tasks;
const [, ops, crew] = world.spaces;
const [approval] = world.requests;
if (!task || !approvalTask || !ops || !crew || !approval) {
  throw new Error(
    "Link notice stories require the task, request and space records.",
  );
}
const namespace = world.org.slug;
const origin = "https://lorebay.example.com";
const storySpaces = world.spaces.map(({ id, name, icon, tint, lead }) => ({
  id,
  name,
  icon,
  tint,
  lead: lead ?? false,
  href: origin + routePath("space", { namespace, space: id }),
  waiting: 0,
  changed: false,
}));
const requestKey = "R-20";
const requestAddress =
  origin + routePath("request", { namespace, space: ops.id, key: requestKey });
const authorizedDecision = requestCommands(
  {
    kind: approval.kind.toLowerCase(),
    target: { kind: "task" },
    decisions: [
      { operation: "approve_request" },
      { operation: "decline_request" },
    ],
  },
  requestKey,
  `${namespace}/${ops.id}`,
);
if (!authorizedDecision)
  throw new Error("Missing authorized Link Notice commands.");
const decisionArgs = {
  object: {
    kind: "request",
    key: requestKey,
    title: approvalTask.title,
    space: ops.name,
  },
  address: requestAddress,
  decide: authorizedDecision,
  frame: "shell",
} satisfies LinkNoticeViewProps;

const longNamespace = world.worstCase.org.slug;
const longDecisionArgs = {
  object: {
    ...decisionArgs.object,
    title: world.worstCase.spaceName,
    space: world.worstCase.spaceName,
  },
  address:
    origin +
    routePath("request", {
      namespace: longNamespace,
      space: ops.id,
      key: requestKey,
    }),
  decide: requestCommands(
    {
      kind: "blocked_goal",
      target: { kind: "goal" },
      decisions: [{ operation: "answer_goal" }, { operation: "ack_goal" }],
    },
    requestKey,
    `${longNamespace}/${ops.id}`,
  ),
  frame: "shell",
} satisfies LinkNoticeViewProps;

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

export const Space: Story = {
  name: "Link notice for a space",
  args: {
    object: { kind: "space", key: crew.id, title: crew.name },
    address: origin + routePath("space", { namespace, space: crew.id }),
    frame: "standalone",
  },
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
    await expect(controls).toHaveLength(
      1 + decisionArgs.decide.commands.length,
    );
    for (const [index, command] of decisionArgs.decide.commands.entries()) {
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
  args: longDecisionArgs,
};

export const LongTitleAndAddressPhone: Story = {
  name: "A long title and address on a phone",
  args: longDecisionArgs,
  globals: { viewport: { value: "phone", isRotated: false } },
};

import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { routePath } from "../../routes";
import { requestCommands } from "../../tables/request-commands";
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
const decisionArgs = {
  object: {
    kind: "request",
    key: requestKey,
    title: approvalTask.title,
    space: ops.name,
  },
  address: requestAddress,
  decide: requestCommands(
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

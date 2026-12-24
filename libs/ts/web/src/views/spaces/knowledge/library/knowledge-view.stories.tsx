import { expect, waitFor, within } from "storybook/test";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeStory } from "../../../../sample/knowledge-story";
const meta = {
  title: "Spaces/Knowledge/Landing page",
  component: KnowledgeStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const KnowledgeLandingPage: Story = {
  ...story("default"),
  name: "Knowledge landing page",
};
export const KnowledgeLandingPagePhone: Story = {
  ...story("default", true),
  name: "Phone, the Knowledge tab",
};
export const Large: Story = { ...story("large"), name: "312 entries" };
export const LargePhone: Story = {
  ...story("large", true),
  name: "312 entries on a phone",
};
export const Viewer: Story = { ...story("viewer"), name: "Viewer" };
export const ViewerPhone: Story = {
  ...story("viewer", true),
  name: "Viewer on a phone",
};
export const Contributor: Story = {
  ...story("contributor"),
  name: "Contributor",
};
export const ContributorPhone: Story = {
  ...story("contributor", true),
  name: "Contributor on a phone",
};
export const Others: Story = { ...story("others"), name: "Waiting on others" };
export const OthersPhone: Story = {
  ...story("others", true),
  name: "Waiting on others on a phone",
};
export const OneChangeLeft: Story = {
  ...story("one-left"),
  name: "One change left",
};
export const OneChangeLeftPhone: Story = {
  ...story("one-left", true),
  name: "One change left on a phone",
};
export const Quiet: Story = { ...story("quiet"), name: "Nothing waiting" };
export const QuietPhone: Story = {
  ...story("quiet", true),
  name: "Nothing waiting on a phone",
};
export const OwnChange: Story = {
  ...story("own"),
  name: "A change from you or your agents is waiting",
};
export const OwnChangePhone: Story = {
  ...story("own", true),
  name: "A change from you or your agents is waiting on a phone",
};
export const OwnChangeRedo: Story = {
  ...story("own-redo"),
  name: "A change from you or your agents needs redoing",
};
export const OwnChangeRedoPhone: Story = {
  ...story("own-redo", true),
  name: "A change from you or your agents needs redoing on a phone",
};
export const KnowledgeWithNoEntries: Story = {
  ...story("empty"),
  name: "Knowledge with no entries",
};
export const KnowledgeWithNoEntriesPhone: Story = {
  ...story("empty", true),
  name: "Knowledge with no entries on a phone",
};
export const EmptyConnect: Story = {
  ...story("empty-connect"),
  name: "Empty space · connect your tool",
};
export const EmptyConnectPhone: Story = {
  ...story("empty-connect", true),
  name: "Empty space · connect your tool on a phone",
};
export const EmptyProposed: Story = {
  ...story("empty-proposed"),
  name: "Empty, with a proposed change",
};
export const EmptyProposedPhone: Story = {
  ...story("empty-proposed", true),
  name: "Empty, with a proposed change on a phone",
};
export const Busy: Story = { ...story("busy"), name: "Loading" };
export const BusyPhone: Story = {
  ...story("busy", true),
  name: "Loading on a phone",
};
export const Error: Story = { ...story("error"), name: "Not found" };
export const ErrorPhone: Story = {
  ...story("error", true),
  name: "Not found on a phone",
};
export const Forbidden: Story = { ...story("forbidden"), name: "No access" };
export const ForbiddenPhone: Story = {
  ...story("forbidden", true),
  name: "No access on a phone",
};
export const LoadError: Story = {
  ...story("load-error"),
  name: "Library couldn’t load",
};
export const LoadErrorPhone: Story = {
  ...story("load-error", true),
  name: "Library couldn’t load on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const ReadOnly: Story = {
  ...story("readonly"),
  name: "Read-only space",
};
export const ReadOnlyPhone: Story = {
  ...story("readonly", true),
  name: "Read-only space on a phone",
};
export const WorstCase: Story = { ...story("worst"), name: "Worst case" };
export const WorstCasePhone: Story = {
  ...story("worst", true),
  name: "Worst case",
};

export const DeepPhone: Story = {
  ...story("deep", true),
  name: "Four levels down",
};

export const OpensConnectionPrompt: Story = {
  ...story("empty-connect"),
  name: "Connect a tool from empty Knowledge",
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Connect your tool" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(async () => {
      await expect(
        page.getByRole("dialog", { name: "Connect your tool" }),
      ).toBeVisible();
    });
  },
};

export const ReadOnlyKnowledgeControls: Story = {
  ...story("readonly"),
  name: "Read-only Knowledge with editing withheld",
  play: async ({ canvas }) => {
    await expect(canvas.getByText("This space is read-only.")).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "New entry" }),
    ).not.toBeInTheDocument();
  },
};

export const ViewerKnowledgeControls: Story = {
  ...story("viewer"),
  name: "Knowledge editing stays withheld for a Viewer",
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", { name: "Knowledge" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: "New entry" }),
    ).not.toBeInTheDocument();
  },
};

export const KnowledgeAfterRetry: Story = {
  ...story("load-error"),
  name: "Recover Knowledge controls after retry",
  play: async ({ canvas, userEvent }) => {
    await expect(
      canvas.queryByRole("button", { name: "New entry" }),
    ).not.toBeInTheDocument();
    await userEvent.click(canvas.getByRole("button", { name: "Try again" }));
    await expect(
      await canvas.findByRole("button", { name: "New entry" }),
    ).toBeVisible();
  },
};

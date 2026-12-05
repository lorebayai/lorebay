import { ReassignRequestStory } from "../../../../sample/space-story-route";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { InboxStoryState } from "../../../../sample/inbox";
import { InboxStory } from "../../../../sample/inbox-story";

const meta = {
  title: "Spaces/Requests/Hand off/Inbox",
  component: InboxStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof InboxStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function scenario(state: InboxStoryState, phone = false, name?: string): Story {
  return {
    name,
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const HandOff = {
  ...scenario("hand-off"),
  name: "Hand off a request",
};

export const HandOffPhone = {
  ...scenario("hand-off", true),
  name: "Hand off on a phone",
};

export const AnswerLater = {
  ...scenario("answer-later"),
  name: "Answer later",
};

export const AnswerLaterPhone = {
  ...scenario("answer-later", true),
  name: "Answer later on a phone",
};

function reassign(readerId: string, phone: boolean, name: string): Story {
  return {
    ...scenario("default", phone, name),
    args: { state: "default", readerId, phone },
    render: ({ readerId: reader = readerId, phone = false }) => (
      <ReassignRequestStory phone={phone} readerId={reader} />
    ),
  };
}

export const Reassign: Story = {
  ...reassign(
    "priya",
    false,
    "Reassign as a space Admin, then More request actions and Hand off…",
  ),
  name: "Reassign as a space Admin, then More request actions and Hand off…",
};
export const ReassignOwner: Story = {
  ...reassign(
    "miles",
    false,
    "Reassign as a space Owner, then More request actions and Hand off…",
  ),
  name: "Reassign as a space Owner, then More request actions and Hand off…",
};
export const ReassignPhone: Story = {
  ...reassign(
    "priya",
    true,
    "Reassign on a phone, then More request actions and Hand off…",
  ),
  name: "Reassign on a phone, then More request actions and Hand off…",
};
export const ReassignOwnerPhone: Story = {
  ...reassign("miles", true, "Reassign as a space Owner on a phone"),
  name: "Reassign as a space Owner on a phone",
};

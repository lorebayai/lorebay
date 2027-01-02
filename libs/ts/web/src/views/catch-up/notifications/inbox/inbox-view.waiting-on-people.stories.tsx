import type { Meta, StoryObj } from "@storybook/react-vite";
import type { InboxStoryState } from "../../../../sample/inbox";
import { InboxStory } from "../../../../sample/inbox-story";

const meta = {
  title: "Spaces/Requests/Waiting on people/Inbox",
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

export const WaitingOnPeople = {
  ...scenario("waiting-on-people"),
  name: "Waiting on people",
  tags: ["rtl"],
};

export const WaitingOnPeopleExpanded = {
  ...scenario("waiting-on-people"),
  name: "Waiting on people, one person open",
  args: { state: "waiting-on-people", expandedPeople: "group:miles" },
  tags: ["rtl"],
};

export const WaitingOnPeoplePhone = {
  ...scenario("waiting-on-people", true),
  name: "Waiting on people on a phone",
  tags: ["rtl"],
};

export const AskedByYou = {
  ...scenario("asked-by-you"),
  name: "Asked by you",
};

export const AskedByYouPhone = {
  ...scenario("asked-by-you", true),
  name: "Asked by you · phone",
};

export const WaitingOnPeopleEmpty = {
  ...scenario("waiting-on-people-empty"),
  name: "Nothing waiting on people",
};

export const WaitingOnPeopleEmptyPhone = {
  ...scenario("waiting-on-people-empty", true),
  name: "Nothing waiting on people on a phone",
};

export const AskedByYouEmpty = {
  ...scenario("asked-by-you-empty"),
  name: "Nothing asked by you",
};

export const AskedByYouEmptyPhone = {
  ...scenario("asked-by-you-empty", true),
  name: "Nothing asked by you · phone",
};

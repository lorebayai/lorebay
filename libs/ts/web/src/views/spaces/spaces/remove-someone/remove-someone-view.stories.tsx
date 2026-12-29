import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { MembersStory } from "../../../../sample/members-story";

const meta = {
  title: "Spaces/Spaces/Remove someone",
  component: MembersStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof MembersStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const RemoveWork: Story = {
  name: "Remove with work",
  args: { state: "remove-work" },
};

export const RemoveWithCounts: Story = {
  name: "Remove with counts",
  args: { state: "remove-counts" },
};

export const RemoveNoAnswer: Story = {
  name: "Remove, no answer came back",
  args: { state: "remove-no-answer" },
};

export const RemoveWorkPhone: Story = {
  name: "Remove Work Phone",
  args: { state: "remove-work", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RemoveEmpty: Story = {
  name: "Remove with nothing",
  args: { state: "remove-empty" },
};

export const RemoveEmptyPhone: Story = {
  name: "Remove with nothing on a phone",
  args: { state: "remove-empty", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneRemove: Story = {
  name: "Remove on a phone",
  args: { state: "phone-remove", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneRemovePhone: Story = {
  name: "Phone Remove Phone",
  args: { state: "phone-remove", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PickWhoTakesWorkOnAPhone: Story = {
  name: "Pick who takes the work on a phone",
  args: { state: "remove-work", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "See what changes" }),
    );
    await userEvent.click(
      await page.findByRole("combobox", {
        name: "Pass to · \u2068Crew launch webinar\u2069",
      }),
    );
    await waitFor(async () => {
      await expect(
        await page.findByText("Pass \u2068Crew launch webinar\u2069 to"),
      ).toBeVisible();
    });
  },
};

export const OwnershipRecipient: Story = {
  name: "Ownership Recipient",
  args: { state: "ownership-recipient" },
};

export const OwnershipRecipientPhone: Story = {
  name: "Accept ownership on a phone",
  args: { state: "ownership-recipient", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const RemovingLead: Story = {
  name: "Remove with work, to the removing lead",
  args: { state: "remove-work" },
};

export const MemberDetails: Story = {
  name: "Member details",
  args: { state: "viewer" },
};

export const Roster: Story = { name: "Members", args: { state: "default" } };

import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, within } from "storybook/test";
import { routePath } from "../../../routes";
import { OrgMembersStory } from "../../../sample/members-story";
import { world } from "@lorebay/ui/story-data";

const meta = {
  title: "People/People/Members",
  component: OrgMembersStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default", actorId: "jordan" },
} satisfies Meta<typeof OrgMembersStory>;
export default meta;
type Story = StoryObj<typeof meta>;
const phone = { viewport: { value: "phone", isRotated: false } };

export const Members: Story = {
  play: async ({ canvas, userEvent }) => {
    const row = canvas.getByRole("link", { name: /Miles Carter.*Member/u });
    await expect(row).toHaveAttribute(
      "href",
      routePath("member", { namespace: world.org.slug, username: "miles" }),
    );
    await userEvent.click(row);
    await expect(
      await canvas.findByRole("region", { name: "Sponsored agents" }),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("link", { name: "Back to Members" }),
    );
  },
};

export const MembersOnAPhone: Story = {
  name: "Members on a phone",
  args: { phone: true },
  globals: phone,
};

export const MemberDetails: Story = {
  name: "Member details",
  args: { addressedUsername: "alex" },
};

export const MemberDetailsOnAPhone: Story = {
  ...MemberDetails,
  name: "Member details on a phone",
  args: { ...MemberDetails.args, phone: true },
  globals: phone,
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText("Change roles and remove members on a computer."),
    ).toBeVisible();
    await expect(canvas.queryByRole("button", { name: "Remove" })).toBeNull();
  },
};

export const FormerMember: Story = {
  name: "Former member",
  args: { state: "former", addressedUsername: "priya" },
};

export const FormerMemberOnAPhone: Story = {
  ...FormerMember,
  name: "Former member on a phone",
  args: { ...FormerMember.args, phone: true },
  globals: phone,
};

export const HeadOfMembers: Story = { name: "The head of Members" };

const openRemoval: NonNullable<Story["play"]> = async ({
  canvas,
  canvasElement,
  userEvent,
}) => {
  await userEvent.click(await canvas.findByRole("button", { name: "Remove" }));
  const page = within(canvasElement.ownerDocument.body);
  await expect(
    await page.findByRole("alertdialog", { name: /Remove/ }),
  ).toBeVisible();
};

export const RemoveMember: Story = {
  name: "Remove a member",
  args: { addressedUsername: "priya" },
  play: openRemoval,
};

export const RemoveMemberNoWork: Story = {
  name: "Remove a member with no work",
  args: { addressedUsername: "dana" },
  play: openRemoval,
};

export const OrgSettingsOnAPhone: Story = {
  name: "Org settings on a phone",
  args: { state: "settings-index", phone: true },
  globals: phone,
};

export const Admin: Story = { args: { addressedUsername: "alex" } };
export const AdminOnAPhone: Story = {
  ...MemberDetailsOnAPhone,
  name: "Admin on a phone",
};
export const Member: Story = {
  args: { actorId: "elena", addressedUsername: "priya" },
};
export const MemberOnAPhone: Story = {
  name: "Member on a phone",
  args: { ...Member.args, phone: true },
  globals: phone,
};

export const Search: Story = { args: { state: "search" } };
export const NoMatch: Story = { name: "No match", args: { state: "no-match" } };
export const PageTwo: Story = { name: "Page two", args: { state: "page-two" } };
export const PageThree: Story = {
  name: "Page three",
  args: { state: "page-three" },
};
export const Offline: Story = {
  args: { state: "offline", addressedUsername: "miles" },
};
export const OfflineOnAPhone: Story = {
  name: "Offline on a phone",
  args: { ...Offline.args, phone: true },
  globals: phone,
};

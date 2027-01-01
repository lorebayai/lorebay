import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../routes";
import { OrgMembersStory } from "../../../sample/members-story";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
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
  args: {
    membersWaiting: <SlotPlaceholder name="membersWaiting" layout="block" />,
    membersAction: <SlotPlaceholder name="membersAction" />,
    memberRowEnd: { jordan: <SlotPlaceholder name="memberRowEnd" /> },
    membersFooter: <SlotPlaceholder name="membersFooter" layout="block" />,
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      canvas.queryByRole("navigation", { name: "Members pages" }),
    ).toBeNull();
    const row = canvas.getByRole("link", { name: /Miles Carter.*Member/u });
    await expect(row).toHaveAttribute(
      "href",
      `${routePath("member", { namespace: world.org.slug, username: "miles" })}?person=miles`,
    );
    await userEvent.click(row);
    const panel = within(
      await page.findByRole("dialog", { name: "Member record" }),
    );
    await userEvent.click(panel.getByRole("button", { name: /^Agents /u }));
    await waitFor(() =>
      expect(
        panel.getByRole("region", { name: "Sponsored agents" }),
      ).toBeVisible(),
    );
    await userEvent.click(
      panel.getByRole("button", { name: "Close the panel" }),
    );
    await waitFor(() => expect(row).toHaveFocus());
  },
};

export const MembersOnAPhone: Story = {
  name: "Members on a phone",
  args: { phone: true },
  globals: phone,
};

export const MembersOnANarrowScreen: Story = {
  name: "Members on a narrow screen",
  args: { ...Members.args, phone: true },
  globals: phone,
  tags: ["rtl"],
};

export const MemberDetails: Story = {
  name: "Member details",
  args: { addressedUsername: "alex" },
};

const roleName = (phone: boolean | undefined, role: string) =>
  phone
    ? new RegExp(`^Role\\s*${role}`, "u")
    : `Role for \u2068Priya Nair\u2069: ${role}`;

export const MemberDetailsOnAPhone: Story = {
  ...MemberDetails,
  name: "Member details on a phone",
  args: { ...MemberDetails.args, phone: true },
  globals: phone,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expect(
      await canvas.findByRole("button", { name: /^Role\s/u }),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Member actions" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("menuitem", { name: "Remove…" }),
    ).toBeVisible();
    await userEvent.keyboard("{Escape}");
    await expect(canvas.queryByText("Change on a computer")).toBeNull();
  },
};

export const RolePickerOnAPhone: Story = {
  name: "Role picker on a phone",
  args: { state: "host-role", addressedUsername: "priya", phone: true },
  globals: phone,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("button", {
        name: roleName(true, "Member"),
      }),
    );
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog");
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
    });
    const inside = within(dialog);
    await expect(
      inside.getByRole("radio", { name: /^Member\b/u }),
    ).toHaveAttribute("aria-checked", "true");
    await expect(
      inside.getByRole("button", { name: "Choose a new role" }),
    ).toBeDisabled();
  },
};

async function openReaderPreview({
  args,
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", {
      name: roleName(args.phone, "Member"),
    }),
  );
  await userEvent.click(
    await page.findByRole(args.phone ? "radio" : "menuitemradio", {
      name: /^Viewer\b/u,
    }),
  );
  if (args.phone) {
    await userEvent.click(
      await page.findByRole("button", {
        name: /^Make \u2068Priya\u2069 a viewer$/u,
      }),
    );
  }
  const dialog = await page.findByRole("alertdialog", {
    name: "Make \u2068Priya Nair\u2069 a viewer?",
  });
  await waitFor(async () => {
    await expect(dialog).toBeVisible();
  });
  return within(dialog);
}

const threeServerLines = [
  "They leave the Weekly digest list.",
  "They lose access to the quarterly forecast report.",
  "Their scheduled summary email stops.",
] as const;

async function expectRoleButtonsInSight(buttons: readonly HTMLElement[]) {
  for (const button of buttons) {
    await expect(button).toBeVisible();
    const ownerDoc = button.ownerDocument;
    const height =
      ownerDoc.defaultView?.innerHeight ??
      ownerDoc.documentElement.clientHeight;
    const rect = button.getBoundingClientRect();
    await expect(rect.top).toBeGreaterThanOrEqual(0);
    await expect(rect.bottom).toBeLessThanOrEqual(height);
  }
}

export const RoleChangeOnAPhone: Story = {
  name: "Role change on a phone",
  args: { state: "host-role", addressedUsername: "priya", phone: true },
  globals: phone,
  play: async (context) => {
    const details = await openReaderPreview(context);
    await expect(
      details.getByText("They leave the Weekly digest list."),
    ).toBeVisible();
    await expectRoleButtonsInSight([
      details.getByRole("button", { name: "Cancel" }),
      details.getByRole("button", { name: "Make viewer" }),
    ]);
    await context.userEvent.click(
      details.getByRole("button", { name: "See what changes" }),
    );
    await expect(
      details.getByText(/^1 goal and 2 requests in 1 private space/u),
    ).toBeVisible();
    await expect(
      details.queryByText("They leave the Weekly digest list."),
    ).not.toBeVisible();
    await context.userEvent.click(
      details.getByRole("button", { name: "Back" }),
    );
  },
};

export const RemoveAMemberOnAPhone: Story = {
  name: "Remove a member on a phone",
  args: { addressedUsername: "priya", phone: true },
  globals: phone,
  play: async (context) => {
    const dialog = await openRemoval(context);
    await expect(
      dialog.getByText("Past work stays. Sign-ins and tokens end."),
    ).toBeVisible();
    const agent = dialog.getByRole("button", { name: /1 Agent stops/u });
    await context.userEvent.click(agent);
    await expect(agent).toHaveAttribute("aria-expanded", "true");
    await expect(dialog.getByText("Quill", { exact: true })).toBeVisible();
    await context.userEvent.keyboard("{Escape}");
    const page = within(context.canvasElement.ownerDocument.body);
    await waitFor(() => expect(page.queryByRole("alertdialog")).toBeNull());
  },
};

export const FormerMember: Story = {
  name: "Former member",
  args: { state: "former", addressedUsername: "priya" },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByText("Former member")).toBeVisible();
  },
};

export const FormerMemberOnAPhone: Story = {
  ...FormerMember,
  name: "Former member on a phone",
  args: { ...FormerMember.args, phone: true },
  globals: phone,
};

export const HeadOfMembers: Story = { name: "The head of Members" };

const openRemoval = async ({
  args,
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) => {
  const page = within(canvasElement.ownerDocument.body);
  if (args.phone)
    await userEvent.click(
      await page.findByRole("button", { name: "Member actions" }),
    );
  await userEvent.click(
    await page.findByRole(args.phone ? "menuitem" : "button", {
      name: "Remove…",
    }),
  );
  return waitFor(async () => {
    const dialog = within(page.getByRole("alertdialog", { name: /Remove/u }));
    await expect(
      dialog.getByRole("button", { name: /^Remove \S/u }),
    ).toBeEnabled();
    return dialog;
  });
};

export const RemoveMember: Story = {
  name: "Remove a member",
  args: { addressedUsername: "priya" },
  play: async (context) => {
    const dialog = await openRemoval(context);
    for (const effect of [
      "Task canceled",
      "Can now read",
      "Past work stays. Sign-ins and tokens end.",
    ]) {
      await waitFor(() =>
        expect(
          dialog.getByText(effect, { exact: true }).checkVisibility({
            opacityProperty: true,
            visibilityProperty: true,
          }),
        ).toBe(true),
      );
    }
  },
};

export const LeaveOrganization: Story = {
  name: "Leave your organization",
  args: { actorId: "dana", addressedUsername: "dana" },
  play: async ({ args, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    if (args.phone) {
      await userEvent.click(
        await page.findByRole("button", { name: "Member actions" }),
      );
    }
    await userEvent.click(
      await page.findByRole(args.phone ? "menuitem" : "button", {
        name: "Leave…",
      }),
    );
    await waitFor(async () => {
      const dialog = within(
        page.getByRole("alertdialog", { name: /^Leave /u }),
      );
      await expect(
        dialog.getByRole("button", { name: /^Leave$/u }),
      ).toBeEnabled();
      await expect(
        dialog.getByRole("button", { name: /^Cancel$/u }).checkVisibility({
          opacityProperty: true,
          visibilityProperty: true,
        }),
      ).toBe(true);
    });
  },
};

export const LeaveOrganizationOnAPhone: Story = {
  ...LeaveOrganization,
  name: "Leave your organization on a phone",
  args: { ...LeaveOrganization.args, phone: true },
  globals: phone,
};

export const RemoveMemberClosed: Story = {
  name: "Remove a member, closed",
  args: RemoveMember.args,
  play: async (context) => {
    await openRemoval(context);
  },
};

export const RemoveMemberAsAlex: Story = {
  ...RemoveMember,
  name: "Alex removes a member",
  args: { ...RemoveMember.args, actorId: "alex" },
};

export const RemoveMemberNoWork: Story = {
  name: "Remove a member with no work",
  args: { addressedUsername: "dana" },
  play: async (context) => {
    const dialog = await openRemoval(context);
    // The member panel behind the box hides itself, which `toBeVisible` counts against the box.
    await waitFor(() =>
      expect(
        dialog
          .getByText("Past work stays. Sign-ins and tokens end.")
          .checkVisibility({
            opacityProperty: true,
            visibilityProperty: true,
          }),
      ).toBe(true),
    );
    await expect(dialog.queryByText("Who takes over")).toBeNull();
  },
};

export const OrgSettingsOnAPhone: Story = {
  name: "Org settings on a phone",
  args: { state: "settings-index", phone: true },
  globals: phone,
  play: async ({ canvas }) => {
    await expect(
      await canvas.findByRole("link", { name: /Members/u }),
    ).toBeVisible();
    await expect(
      await canvas.findByRole("link", { name: /Audit log/u }),
    ).toBeVisible();
    await expect(
      await canvas.findByRole("link", { name: /Agents/u }),
    ).toBeVisible();
    await expect(
      await canvas.findByRole("link", { name: /Requests waiting on you/u }),
    ).toBeVisible();
    await expect(canvas.queryByText(/on a computer/iu)).toBeNull();
  },
};

export const Admin: Story = {
  args: { actorId: "alex", addressedUsername: "priya" },
};
export const AdminOnAPhone: Story = {
  ...MemberDetailsOnAPhone,
  name: "Admin on a phone",
  args: { ...Admin.args, phone: true },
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

export const Loading: Story = { args: { state: "list-loading" } };
export const LoadingOnAPhone: Story = {
  name: "Loading on a phone",
  args: { ...Loading.args, phone: true },
  globals: phone,
};

export const LoadFailed: Story = {
  name: "Members can’t load",
  args: { state: "list-failed" },
};
export const LoadFailedOnAPhone: Story = {
  name: "Members can’t load on a phone",
  args: { ...LoadFailed.args, phone: true },
  globals: phone,
};
export const FormerAmongMembers: Story = {
  name: "Former members shown",
  args: { state: "former" },
};
export const FormerAmongMembersOnAPhone: Story = {
  name: "Former members shown on a phone",
  args: { ...FormerAmongMembers.args, phone: true },
  globals: phone,
};
export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};
export const NotFoundOnAPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true },
  globals: phone,
};
export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access" },
};
export const NoAccessOnAPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true },
  globals: phone,
};
export const ReadOnly: Story = {
  name: "Read only",
  args: { state: "read-only", addressedUsername: "miles" },
};
export const ReadOnlyOnAPhone: Story = {
  name: "Read only on a phone",
  args: { ...ReadOnly.args, phone: true },
  globals: phone,
};
export const OfflineCached: Story = {
  name: "Offline with the last roster",
  args: { state: "offline-cached", addressedUsername: "miles" },
};
export const OfflineCachedOnAPhone: Story = {
  name: "Offline with the last roster on a phone",
  args: { ...OfflineCached.args, phone: true },
  globals: phone,
};
export const NoMatchOnAPhone: Story = {
  name: "No match on a phone",
  args: { state: "no-match", phone: true },
  globals: phone,
};
export const PageTwoOnAPhone: Story = {
  name: "Page two on a phone",
  args: { state: "page-two", phone: true },
  globals: phone,
};
export const PageThreeOnAPhone: Story = {
  name: "Page three on a phone",
  args: { state: "page-three", phone: true },
  globals: phone,
};
export const WorstCase: Story = {
  name: "1,284 people",
  args: { state: "worst-case" },
};
export const WorstCaseOnAPhone: Story = {
  name: "1,284 people on a phone",
  args: { state: "worst-case", phone: true },
  globals: phone,
};
export const WorstCaseDetails: Story = {
  name: "A long member name",
  args: {
    state: "worst-case-details",
    addressedUsername: world.worstCase.long.id,
  },
};
export const WorstCaseDetailsOnAPhone: Story = {
  name: "A long member name on a phone",
  args: { ...WorstCaseDetails.args, phone: true },
  globals: phone,
};

export const RecordLoading: Story = {
  name: "A record loading",
  args: { state: "record-loading", addressedUsername: "priya" },
};
export const RecordLoadingOnAPhone: Story = {
  name: "A record loading on a phone",
  args: { ...RecordLoading.args, phone: true },
  globals: phone,
};
export const RecordFailed: Story = {
  name: "A record can’t load",
  args: { state: "record-failed", addressedUsername: "priya" },
};
export const RecordFailedOnAPhone: Story = {
  name: "A record can’t load on a phone",
  args: { ...RecordFailed.args, phone: true },
  globals: phone,
};
export const ManyAgents: Story = {
  name: "A member with many agents",
  args: { state: "many-agents", addressedUsername: "miles" },
};
export const ManyAgentsOnAPhone: Story = {
  name: "A member with many agents on a phone",
  args: { ...ManyAgents.args, phone: true },
  globals: phone,
};
const showRemovalChanges: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  const body = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await body.findByRole("button", { name: /30 Tasks canceled/u }),
  );
};

export const ManyEffects: Story = {
  name: "Remove a member with many effects",
  args: { state: "many-effects", addressedUsername: "miles", actorId: "elena" },
  play: showRemovalChanges,
};
export const ManyEffectsPhone: Story = {
  ...ManyEffects,
  name: "Remove a member with many effects on a phone",
  args: { ...ManyEffects.args, phone: true },
  globals: phone,
};

export const RoleSaving: Story = {
  name: "A role change on its way",
  args: { state: "role-saving", addressedUsername: "priya" },
};
export const RoleSaved: Story = {
  name: "A role change saved",
  args: { state: "role-saved", addressedUsername: "priya" },
};
export const RoleRefused: Story = {
  name: "A role change refused",
  args: { state: "role-refused", addressedUsername: "alex" },
};
export const RoleUnanswered: Story = {
  name: "A role change with no answer",
  args: { state: "role-unanswered", addressedUsername: "priya" },
};
export const RoleResumedChangedPreview: Story = {
  name: "A role change whose preview changed after sign-in",
  args: { state: "role-resumed-changed-preview", addressedUsername: "priya" },
  play: async ({ canvasElement, userEvent, args }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("alertdialog", {
      name: "Make \u2068Priya Nair\u2069 a viewer?",
    });
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
    });
    const inside = within(dialog);
    await expect(
      inside.getByText(
        "What this change does is different now. Check the list above and confirm to continue.",
      ),
    ).toBeVisible();
    await userEvent.click(
      inside.getByRole("button", { name: "See what changes" }),
    );
    await waitFor(() =>
      expect(
        inside.getByText(/^1 goal and 2 requests in 1 private space/u),
      ).toBeVisible(),
    );
    if (args.phone) {
      await userEvent.click(inside.getByRole("button", { name: "Back" }));
    }
    await expect(
      page.getByRole("button", { name: roleName(args.phone, "Member") }),
    ).toBeVisible();
    await userEvent.click(inside.getByRole("button", { name: "Make viewer" }));
    await expect(await page.findByText("Saved")).toBeVisible();
  },
};
export const RoleResumedChangedPreviewOnAPhone: Story = {
  ...RoleResumedChangedPreview,
  name: "A role change whose preview changed after sign-in on a phone",
  args: { ...RoleResumedChangedPreview.args, phone: true },
  globals: phone,
};
export const RemovalLoading: Story = {
  name: "A removal being checked",
  args: { state: "removal-loading", addressedUsername: "priya" },
};
export const RemovalCanceledOnly: Story = {
  name: "A removal with only canceled tasks",
  args: { state: "removal-canceled-only", addressedUsername: "priya" },
};
export const RemovalCanceledOnlyOnAPhone: Story = {
  ...RemovalCanceledOnly,
  name: "A removal with only canceled tasks on a phone",
  args: {
    state: "removal-canceled-only",
    addressedUsername: "priya",
    phone: true,
  },
  globals: phone,
};
export const RemovalFailed: Story = {
  name: "A removal that couldn’t be checked",
  args: { state: "removal-failed", addressedUsername: "priya" },
};
export const RemovalRefused: Story = {
  name: "A removal refused",
  args: { state: "removal-refused", addressedUsername: "priya" },
};
export const RemovalUnanswered: Story = {
  name: "A removal with no answer",
  args: { state: "removal-unanswered", addressedUsername: "priya" },
};

const checkHeldHostRole: NonNullable<Story["play"]> = async ({
  canvasElement,
}) => {
  const canvas = within(canvasElement.ownerDocument.body);
  const record = within(
    await canvas.findByRole("region", { name: /Priya Nair/u }),
  );
  await expect(await record.findByText("Viewer")).toBeVisible();
  await expect(record.queryByRole("button", { name: /Viewer/u })).toBeNull();
  await expect(
    canvas.queryByRole("button", { name: /^Role for /u }),
  ).toBeNull();
  await expect(record.queryByText(/on a computer/iu)).toBeNull();
};

export const HostRoleInPicker: Story = {
  name: "A server's role in the role picker",
  args: { state: "host-role", addressedUsername: "priya" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", {
        name: "Role for \u2068Priya Nair\u2069: Member",
      }),
    );
    const option = await page.findByRole("menuitemradio", {
      name: /^Viewer\b/u,
    });
    await waitFor(async () => {
      await expect(option).toBeVisible();
    });
    const options = page.getAllByRole("menuitemradio");
    await expect(options).toHaveLength(3);
    await expect(options[0]).toHaveTextContent(/^Admin/u);
    await expect(options[1]).toHaveTextContent(/^Member/u);
    await expect(options[2]).toBe(option);
    await expect(options[2]).toHaveTextContent(/Reads in every space/u);
    await expect(
      within(option).getByText("Reads in every space"),
    ).toBeVisible();
  },
};

export const GiveRoleCappingSpaceRoles: Story = {
  name: "Give a role that caps Space roles",
  args: { state: "host-role", addressedUsername: "priya" },
  play: async (context) => {
    const details = await openReaderPreview(context);
    await expect(details.getByText(/\bQuill\b/u)).toBeVisible();
    await expect(
      details.getAllByText("They leave the Weekly digest list."),
    ).toHaveLength(1);
    await expect(
      details.getByText("They leave the Weekly digest list."),
    ).toBeVisible();
    await expectRoleButtonsInSight([
      details.getByRole("button", { name: "Cancel" }),
      details.getByRole("button", { name: "Make viewer" }),
    ]);
    await context.userEvent.click(
      details.getByRole("button", { name: "See what changes" }),
    );
    await waitFor(() =>
      expect(
        details.getByText("Admin", { selector: "bdi" }).closest("li"),
      ).toHaveTextContent("Crew launch · Admin → Viewer"),
    );
    await expect(
      details.getByText("G-3", { selector: "bdi" }).parentElement,
    ).toHaveTextContent("G-3 · passes to Crew launch’s Owner");
    await expect(
      details.getByText(/^1 goal and 2 requests in 1 private space/u),
    ).toBeVisible();
    await expect(
      details.getAllByText("They leave the Weekly digest list."),
    ).toHaveLength(1);
  },
};

export const GiveRoleWithThreeServerLines: Story = {
  name: "Give a role with three server lines",
  args: { state: "host-role-three-lines", addressedUsername: "priya" },
  play: async (context) => {
    const details = await openReaderPreview(context);
    for (const line of threeServerLines) {
      await expect(details.getAllByText(line)).toHaveLength(1);
      await expect(details.getByText(line)).toBeVisible();
    }
    await expectRoleButtonsInSight([
      details.getByRole("button", { name: "Cancel" }),
      details.getByRole("button", { name: "Make viewer" }),
    ]);
  },
};

export const GiveRoleWithThreeServerLinesOnAPhone: Story = {
  ...GiveRoleWithThreeServerLines,
  name: "Give a role with three server lines on a phone",
  args: { ...GiveRoleWithThreeServerLines.args, phone: true },
  globals: phone,
};

async function openLiftPreview({
  args,
  canvasElement,
  userEvent,
}: Parameters<NonNullable<Story["play"]>>[0]) {
  const page = within(canvasElement.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", {
      name: roleName(args.phone, "Viewer"),
    }),
  );
  await userEvent.click(
    await page.findByRole(args.phone ? "radio" : "menuitemradio", {
      name: /^Member\b/u,
    }),
  );
  if (args.phone) {
    await userEvent.click(
      await page.findByRole("button", {
        name: /^Make \u2068Priya\u2069 a member$/u,
      }),
    );
  }
  const dialog = await page.findByRole("alertdialog", {
    name: "Make \u2068Priya Nair\u2069 a member?",
  });
  await waitFor(async () => {
    await expect(dialog).toBeVisible();
  });
}

export const LiftRoleCappingSpaceRoles: Story = {
  name: "Lift a role that caps Space roles",
  args: { state: "host-role-lift", addressedUsername: "priya" },
  play: async (context) => {
    await openLiftPreview(context);
  },
};

export const LiftRoleCappingSpaceRolesOnAPhone: Story = {
  ...LiftRoleCappingSpaceRoles,
  name: "Lift a role that caps Space roles on a phone",
  args: { ...LiftRoleCappingSpaceRoles.args, phone: true },
  globals: phone,
};

export const CoreRoleChangesWhenHostListsCoreRoleIds: Story = {
  name: "A Host that lists Core role IDs",
  args: { state: "host-role-core-ids", addressedUsername: "priya" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const pick = async (from: string, to: RegExp) => {
      await userEvent.click(
        await page.findByRole("button", {
          name: `Role for \u2068Priya Nair\u2069: ${from}`,
        }),
      );
      await userEvent.click(
        await page.findByRole("menuitemradio", { name: to }),
      );
    };
    await pick("Member", /^Admin\b/u);
    await expect(await page.findByText("Saved")).toBeVisible();
    await expect(page.queryByRole("alertdialog")).toBeNull();
    await pick("Admin", /^Member\b/u);
    await expect(
      await page.findByRole("button", {
        name: "Role for \u2068Priya Nair\u2069: Member",
      }),
    ).toBeVisible();
    await expect(page.queryByRole("alertdialog")).toBeNull();
    await pick("Member", /^Viewer\b/u);
    const dialog = await page.findByRole("alertdialog", {
      name: "Make \u2068Priya Nair\u2069 a viewer?",
    });
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
    });
  },
};

export const GiveRoleWithOnlyPrivateSpaces: Story = {
  name: "Give a role with only private spaces",
  args: { state: "host-role-private", addressedUsername: "priya" },
  play: async (context) => {
    const details = await openReaderPreview(context);
    await expect(
      details.getAllByText("They leave the Weekly digest list."),
    ).toHaveLength(1);
    await expect(
      details.getByText("They leave the Weekly digest list."),
    ).toBeVisible();
    await context.userEvent.click(
      details.getByRole("button", { name: "See what changes" }),
    );
    await waitFor(() =>
      expect(
        details.getByText(/^1 goal and 2 requests in 1 private space/u),
      ).toBeVisible(),
    );
    await expect(
      details.getAllByText("They leave the Weekly digest list."),
    ).toHaveLength(1);
    await expect(details.queryByText(/^G-\d+$/u)).toBeNull();
    await expect(details.queryByText("Crew launch")).toBeNull();
  },
};

export const HeldHostRoleWhenOff: Story = {
  name: "A server's role that's no longer offered",
  args: { state: "host-role-off", addressedUsername: "priya" },
  play: async (context) => {
    await checkHeldHostRole(context);
    const { canvas, canvasElement, userEvent } = context;
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Close the panel" }),
    );
    const list = within(await canvas.findByRole("list", { name: "Members" }));
    await expect(
      list.getByRole("link", { name: /Priya Nair.*Viewer/u }),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Find by name" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Role$/u }),
    );
    const memberOption = await page.findByRole("menuitemcheckbox", {
      name: "Member",
    });
    await waitFor(async () => {
      await expect(memberOption).toBeVisible();
    });
    await waitFor(async () => {
      await expect(
        page.queryByRole("menuitemcheckbox", { name: "Viewer" }),
      ).toBeNull();
    });
    memberOption.focus();
    await userEvent.keyboard("{Escape}");
    await waitFor(async () => {
      await expect(
        page.queryByRole("menuitemcheckbox", { name: "Member" }),
      ).toBeNull();
    });
  },
};

export const HeldHostRoleWhenOffOnAPhone: Story = {
  name: "A server's role that's no longer offered on a phone",
  args: { state: "host-role-off", addressedUsername: "priya", phone: true },
  globals: phone,
  play: checkHeldHostRole,
};

export const MembersFilteredByHostRole: Story = {
  name: "Members filtered by a server's role",
  args: { state: "host-role-filter" },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await expect(
      await canvas.findByRole("button", { name: /^Role.*Viewer/u }),
    ).toBeVisible();
    const list = within(canvas.getByRole("list", { name: "Members" }));
    await expect(list.getAllByRole("listitem")).toHaveLength(1);
    await expect(
      list.getByRole("link", { name: /Priya Nair.*Viewer/u }),
    ).toBeVisible();
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole("button", { name: "Display" }));
    await expect(page.queryByRole("menuitem", { name: /^Sort/u })).toBeNull();
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Former members" }),
    );
    await userEvent.keyboard("{Escape}");
    await expect(
      await canvas.findByRole("button", { name: /^Show.*Former/u }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: /^Role.*Viewer/u }),
    ).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: /^Role$/u }));
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Viewer" }),
    );
    await expect(
      await canvas.findByRole("button", { name: /^Role.*Viewer/u }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("button", { name: /^Show.*Former/u }),
    ).toBeNull();
  },
};

export const MembersFilteredByHostRoleOnAPhone: Story = {
  name: "Members filtered by a server's role on a phone",
  args: { state: "host-role-filter", phone: true },
  globals: phone,
  play: async ({ canvas, canvasElement, userEvent }) => {
    const list = within(await canvas.findByRole("list", { name: "Members" }));
    await expect(list.getAllByRole("listitem")).toHaveLength(1);
    await expect(
      list.getByRole("link", { name: /Priya Nair.*Viewer/u }),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Filters · 1" }),
    );
    const page = within(canvasElement.ownerDocument.body);
    const remove = await page.findByRole("button", {
      name: "Remove Role: \u2068Viewer\u2069",
    });
    const chip = await page.findByRole("button", {
      name: "Viewer",
      pressed: true,
    });
    await waitFor(async () => {
      await expect(remove).toBeVisible();
      await expect(chip).toBeVisible();
    });
  },
};

export const MembersWithoutAgentTiles: Story = {
  name: "Members without agent tiles",
  args: { state: "no-agent-tiles" },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const list = within(await canvas.findByRole("list", { name: "Members" }));
    await expect(list.queryByText("2 agents", { exact: true })).toBeNull();
    await userEvent.click(canvas.getByRole("button", { name: /^Display$/u }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("menuitemcheckbox", { name: "Work" }),
    );
    await userEvent.keyboard("{Escape}");
    await expect(list.getByText("2 agents", { exact: true })).toBeVisible();
    await expect(list.getAllByText("1 agent", { exact: true })).toHaveLength(3);
  },
};

export const RemovalStandard: Story = {
  name: "Remove a member, standard",
  args: {
    state: "removal-standard",
    addressedUsername: "priya",
    actorId: "elena",
  },
};
export const RemovalFullClosed: Story = {
  name: "Remove a member, full preview",
  args: { state: "many-effects", addressedUsername: "miles", actorId: "elena" },
};
export const RemovalFullAgents: Story = {
  ...RemovalFullClosed,
  name: "Remove a member, agents open",
  play: async ({ canvasElement, userEvent }) => {
    await userEvent.click(
      await within(canvasElement.ownerDocument.body).findByRole("button", {
        name: /9 Agents stop/u,
      }),
    );
  },
};
export const RemovalFullFace: Story = {
  ...RemovalFullClosed,
  name: "Remove a member, successor open",
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", {
        name: /Aleksandra Wiśniewska-Kowalczyk.* takes over/u,
      }),
    );
    const showAll = await page.findByRole("button", { name: "Show all 5" });
    await waitFor(() => {
      if (!showAll.checkVisibility({ opacityProperty: true })) {
        throw new Error("The successor’s list is still opening.");
      }
    });
  },
};
export const RemovalNamedWithdrawal: Story = {
  name: "Remove a member with a named withdrawal",
  args: { state: "removal-named-withdrawal", addressedUsername: "miles" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "3 Tasks canceled" }),
    );
    const withdrawal = await page.findByRole("link", {
      name: "Merge the two discount rules into one",
    });
    await waitFor(() => {
      if (!withdrawal.checkVisibility({ opacityProperty: true })) {
        throw new Error("The withdrawn request is still opening.");
      }
    });
    await expect(page.queryByRole("button", { name: /Show all/u })).toBeNull();
  },
};
export const RemovalPrivateWithdrawal: Story = {
  name: "Remove a member with a private withdrawal",
  args: { state: "removal-private-withdrawal", addressedUsername: "miles" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "1 Task canceled" }),
    );
    const consequence = await page.findByText("1 request withdrawn", {
      exact: true,
    });
    await waitFor(() => {
      if (!consequence.checkVisibility({ opacityProperty: true })) {
        throw new Error("The private withdrawal row is still opening.");
      }
    });
    await expect(consequence.closest("li")).toHaveTextContent(
      "In private spaces",
    );
  },
};
export const RemovalFromUsersFile: Story = {
  name: "Remove a member, Users file",
  args: { state: "removal-outside", addressedUsername: "priya" },
};
export const RemovalWorking: Story = {
  ...RemovalFullClosed,
  name: "Remove a member, working",
  args: { state: "removal-working", addressedUsername: "miles" },
};
export const RemovalChanged: Story = {
  ...RemovalFullClosed,
  name: "Remove a member, changed",
  args: { state: "removal-changed", addressedUsername: "miles" },
  play: showRemovalChanges,
};
export const RemovalZero: Story = {
  name: "Remove a member, zero losses",
  args: { state: "removal-zero", addressedUsername: "dana" },
};
export const RemovalLargeNumbers: Story = {
  name: "Remove a member, large numbers",
  args: { state: "removal-large", addressedUsername: "miles" },
};

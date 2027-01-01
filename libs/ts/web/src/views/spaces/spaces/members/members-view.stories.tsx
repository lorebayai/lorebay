import { refuseClipboard } from "../../../../sample/story-clipboard";
import { world } from "@lorebay/ui/story-data";
import { useContext } from "react";
import { expect, fn, userEvent, waitFor, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import { sharedFrame } from "../../../../sample/frame";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import {
  sampleReader,
  storySpaceMembership,
} from "../../../../sample/story-account";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { personalFirstSpaceStory } from "../../../../sample/personal-first-space-story";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  FoundMemberFill,
  MembersStory,
  foundMember,
  foundMemberNote,
} from "../../../../sample/members-story";

const meta = {
  title: "Spaces/Spaces/Members",
  component: MembersStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof MembersStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Lead: Story = { name: "Members", args: { state: "lead" } };

export const LeadPhone: Story = {
  name: "Lead on a phone",
  args: { state: "lead", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpaceMoved: Story = {
  name: "Space moved",
  args: { state: "lead", moved: true },
};

export const SpaceMovedPhone: Story = {
  name: "Space moved on a phone",
  args: { state: "lead", phone: true, moved: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotLead: Story = {
  name: "Not a lead",
  args: { state: "not-lead" },
};

export const NotLeadPhone: Story = {
  name: "Not a lead on a phone",
  args: { state: "not-lead", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Former: Story = { name: "Former", args: { state: "former" } };

export const FormerPhone: Story = {
  name: "Former on a phone",
  args: { state: "former", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const LastOwner: Story = {
  name: "Last Owner refused",
  args: { state: "last-owner" },
};

export const LastOwnerPhone: Story = {
  name: "Last Owner refused on a phone",
  args: { state: "last-owner", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Add: Story = {
  name: "Add people",
  args: {
    state: "add",
    addPeopleOutside: () => (
      <SlotPlaceholder name="addPeopleOutside" layout="block" />
    ),
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const role = dialog.getByRole("combobox", { name: /Role in/u });
    await userEvent.click(role);
    const list = await page.findByRole("listbox");
    const popup = list.closest('[data-slot="select-content"]');
    await waitFor(() =>
      expect(popup).toHaveStyle({ width: getComputedStyle(role).width }),
    );
    await userEvent.keyboard("{Escape}");
    await waitFor(() => expect(list).not.toBeVisible());
    await expect(role).toHaveFocus();
  },
};

export const AddPhone: Story = {
  name: "Add people on a phone",
  args: { state: "add", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddReadOnly: Story = {
  name: "Add people, someone read-only",
  args: { state: "add-read-only" },
};

export const AddReadOnlyPhone: Story = {
  name: "Add people, someone read-only on a phone",
  args: { state: "add-read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddMatchingPerson: Story = {
  name: "Add people, choose a matching member",
  args: AddReadOnly.args,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const search = dialog.getByRole("searchbox");
    await userEvent.clear(search);
    await userEvent.type(search, "a");
    const picker = await dialog.findByRole("combobox", { name: "Person" });
    await userEvent.click(picker);
    await userEvent.click(
      await page.findByRole("option", { name: "Alex Novak" }),
    );
    await expect(
      within(picker).getByText("Alex Novak", { exact: true }),
    ).toBeVisible();
    await expect(
      picker.querySelector('[data-slot="avatar"]'),
    ).toBeInTheDocument();
    await expect(
      dialog
        .getAllByText("Alex Novak", { exact: true })
        .filter((element) => !element.closest('[data-slot="select-content"]')),
    ).toHaveLength(1);
    await expect(dialog.getByText("Viewer", { exact: true })).toBeVisible();
    await expect(
      dialog.queryByRole("combobox", { name: /Role in/u }),
    ).toBeNull();
    await expect(
      dialog.getByRole("button", { name: "Add", exact: true }),
    ).toBeEnabled();
  },
};

export const AddMatchingPersonPhone: Story = {
  ...AddMatchingPerson,
  name: "Add people, choose a matching member on a phone",
  args: { ...AddMatchingPerson.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotInOrg: Story = {
  name: "Not In Org",
  args: { state: "not-in-org" },
};

export const NotInOrgPhone: Story = {
  name: "Not In Org Phone",
  args: { state: "not-in-org", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFound: Story = {
  name: "Add people, a member found",
  tags: ["rtl"],
  args: { state: "add-found", addPeopleOutside: <FoundMemberFill /> },
  async play({ args, canvasElement, mount }) {
    const first = Promise.withResolvers<string>();
    const later = Promise.withResolvers<string>();
    const readMember = fn(() => later.promise).mockReturnValueOnce(
      first.promise,
    );
    await mount(
      <MembersStory
        {...args}
        addPeopleOutside={<FoundMemberFill readMember={readMember} />}
      />,
    );
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    const input = dialog.getByRole("searchbox");
    await waitFor(() => expect(readMember).toHaveBeenCalledTimes(1));
    await userEvent.type(input, " ");
    await expect(input).toHaveValue(foundMember.email + " ");
    first.resolve(foundMember.id);
    await dialog.findByText(foundMemberNote);
    await expect(readMember).toHaveBeenCalledTimes(1);
    await expect(dialog.getByRole("status")).toHaveTextContent(foundMemberNote);
    await expect(dialog.getByRole("combobox")).toHaveTextContent("Contributor");
    await expect(dialog.getByRole("button", { name: /^Add$/u })).toBeEnabled();
    await userEvent.clear(input);
    const status = dialog.getByRole("status");
    await expect(status).toBeEmptyDOMElement();
    await expect(status).toHaveStyle({ position: "absolute" });
    await expect(dialog.getByRole("button", { name: /^Add$/u })).toBeDisabled();
    await userEvent.type(input, foundMember.email);
    later.resolve(foundMember.id);
    await expect(await dialog.findByText(foundMemberNote)).toBeVisible();
  },
};

export const AddFoundPhone: Story = {
  ...AddFound,
  name: "Add people, a member found on a phone",
  tags: ["rtl"],
  args: { ...AddFound.args, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddFoundRole: Story = {
  name: "Add people, a member found with a role",
  args: {
    state: "add-found",
    addPeopleOutside: <FoundMemberFill role="Viewer" />,
  },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = within(await page.findByRole("dialog"));
    await dialog.findByText(foundMemberNote);
    await expect(dialog.getByRole("combobox")).toHaveTextContent("Viewer");
    await userEvent.click(dialog.getByRole("button", { name: /^Add$/u }));
    await expect(
      await page.findByRole("button", {
        name: new RegExp(`${foundMember.name}.*Viewer`, "u"),
      }),
    ).toBeVisible();
  },
};

export const Viewer: Story = {
  name: "Make a Viewer",
  args: { state: "viewer" },
};

export const ViewerPhone: Story = {
  name: "Make a Viewer on a phone",
  args: { state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Leave: Story = { name: "Leave", args: { state: "leave" } };

export const LeavePhone: Story = {
  name: "Leave on a phone",
  args: { state: "leave", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Details: Story = {
  name: "Member details",
  args: { state: "details" },
};

export const DetailsPhone: Story = {
  name: "Member details on a phone",
  args: { state: "details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PhoneViewPhone: Story = {
  name: "Members on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AgentOk: Story = {
  name: "Agent waiting for an OK",
  args: { state: "agent-ok" },
};

export const AgentOkPhone: Story = {
  name: "Agent waiting for an OK on a phone",
  args: { state: "agent-ok", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const JoinedReach: Story = {
  name: "Joined through reach",
  args: { state: "joined-reach" },
};

export const JoinedReachPhone: Story = {
  name: "Joined through reach on a phone",
  args: { state: "joined-reach", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoMatch: Story = { name: "No match", args: { state: "no-match" } };

export const NoMatchPhone: Story = {
  name: "No match on a phone",
  args: { state: "no-match", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoAccess: Story = {
  name: "No access",
  args: { state: "no-access" },
};

export const NoAccessPhone: Story = {
  name: "No access on a phone",
  args: { state: "no-access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only space",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only space on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DelegatedAdd: Story = {
  name: "Delegated Add",
  args: { state: "delegated-add" },
};

export const DelegatedAddPhone: Story = {
  name: "Add people, as a delegate on a phone",
  args: { state: "delegated-add", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalNamespace: Story = {
  name: "Members in a personal namespace",
  args: {
    state: "personal",
    personalSpaceLineEnd: <SlotPlaceholder name="personalSpaceLineEnd" />,
  },
};

export const PersonalNamespacePhone: Story = {
  name: "Members in a personal namespace on a phone",
  args: { state: "personal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalAgentDetails: Story = {
  name: "Agent details in a personal namespace",
  args: { state: "personal-details" },
};

export const PersonalAgentDetailsPhone: Story = {
  name: "Agent details in a personal namespace on a phone",
  args: { state: "personal-details", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalFirstSpace: Story = {
  ...personalFirstSpaceStory(
    "members",
    "Members of a personal namespace’s first space",
  ),
  name: "Members of a personal namespace’s first space",
};

export const PersonalFirstSpacePhone: Story = {
  ...personalFirstSpaceStory(
    "members",
    "Members of a personal namespace’s first space",
    true,
  ),
  name: "Members of a personal namespace’s first space on a phone",
};

function RoutedMembers({
  readOnly = false,
  webBase: suppliedBase,
}: {
  readOnly?: boolean;
  webBase?: string;
}) {
  const inheritedBase = useContext(FrameWebBase);
  const session = useSpaceStorySession();
  const href = routePath("space_members", {
    namespace: world.org.slug,
    space: "crew",
  });
  const reader = sampleReader(sharedFrame.viewer, undefined, "crew");
  const access = reader && storySpaceMembership(session, reader, "crew");
  const [destination, navigate] = useSpaceStoryNavigation(href);
  return (
    <FrameWebBase.Provider value={suppliedBase ?? inheritedBase}>
      <output aria-label="Space access">
        {access?.role} · {access?.availability}
      </output>
      <SpaceStoryDestination
        href={destination ?? href}
        phone={false}
        readOnly={readOnly}
        signedIn={reader}
        session={session}
        navigate={navigate}
        onBack={() => {
          navigate(href);
        }}
      />
    </FrameWebBase.Provider>
  );
}

export const RoutedReadOnlyOwner: Story = {
  name: "Routed Owner in a read-only frame",
  render: () => <RoutedMembers readOnly webBase="/rowanfield" />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByLabelText("Space access")).toHaveTextContent(
      "Owner · ready",
    );
    await expect(
      await page.findByRole("heading", { name: "Members" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: "Add people" }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      await page.findByRole("button", { name: /Miles Carter/u }),
    );
    await expect(
      await page.findByText("Joined", { exact: true }),
    ).toBeVisible();
    await expect(
      page.getAllByText("Miles Carter", { exact: true }),
    ).toHaveLength(2);
    await expect(
      page.queryByRole("combobox", {
        name: "Role for \u2068Miles Carter\u2069",
      }),
    ).not.toBeInTheDocument();
    await expect(
      page.queryByRole("button", {
        name: "Actions for \u2068Miles Carter\u2069",
      }),
    ).not.toBeInTheDocument();
    await expect(
      page.queryByText(
        /was added to Crew launch|is now a |was removed from Crew launch/u,
      ),
    ).not.toBeInTheDocument();
  },
};

export const RoutedWritableOwner: Story = {
  name: "Routed Owner adds a member",
  render: () => <RoutedMembers />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(await page.findByLabelText("Space access")).toHaveTextContent(
      "Owner · ready",
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Add people" }),
    );
    const dialog = within(await page.findByRole("dialog"));
    await userEvent.type(
      dialog.getByPlaceholderText("Name or email address"),
      "Jordan Ellis",
    );
    await userEvent.click(dialog.getByRole("button", { name: "Add" }));
    await expect(
      await page.findByText("Jordan Ellis was added to Crew launch."),
    ).toBeVisible();
  },
};

export const MemberJoinPromptCopyRefused: Story = {
  name: "Members join prompt copy refused on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Membership actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Copy the join prompt" }),
    );
    await expect(
      await page.findByLabelText("Join prompt to copy by hand"),
    ).toHaveTextContent(/join my Lorebay space crew-launch/u);
  },
};

export const MembersAsServed: Story = {
  name: "Members, as served",
  args: { state: "as-served" },
};

export const MembersAsServedPhone: Story = {
  name: "Members, as served on a phone",
  args: { state: "as-served", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Agents: Story = {
  name: "Agents",
  args: { state: "agents" },
};

export const AgentsPhone: Story = {
  name: "Agents on a phone",
  args: { state: "agents", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WaitingOnYou: Story = {
  name: "Waiting on you",
  args: { state: "waiting" },
};

export const WorkOn: Story = {
  name: "Work on",
  args: { state: "work-on" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
    const work = await page.findByRole("menuitemcheckbox", { name: "Work" });
    if (work.getAttribute("aria-checked") !== "true") {
      await userEvent.click(work);
    }
    await userEvent.keyboard("{Escape}");
    await waitFor(() =>
      expect(
        page.queryByRole("menu", { name: "Display" }),
      ).not.toBeInTheDocument(),
    );
  },
};

export const OverTwentyRows: Story = {
  name: "Over 20 rows",
  args: { state: "over-20" },
};

export const NoAgents: Story = {
  name: "No agents",
  args: { state: "no-agents" },
};

export const DisplayOpen: Story = {
  name: "Display open",
  args: { state: "lead" },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Display" }));
    await waitFor(async () => {
      await expect(
        await page.findByRole("menu", { name: "Display" }),
      ).toBeVisible();
    });
  },
};

export const DisplayChanged: Story = {
  name: "Display changed",
  args: { state: "display-changed" },
};

export const ActionsMenuPhone: Story = {
  name: "Membership actions on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Membership actions" }),
    );
    await waitFor(async () => {
      await expect(
        await page.findByRole("menuitem", { name: "Display" }),
      ).toBeVisible();
    });
  },
};

export const DisplaySheetPhone: Story = {
  name: "Display sheet on a phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: "Membership actions" }),
    );
    await userEvent.click(
      await page.findByRole("menuitem", { name: "Display" }),
    );
    await waitFor(async () => {
      await expect(
        await page.findByRole("heading", { name: "Display" }),
      ).toBeVisible();
    });
  },
};

export const AgentDetailsLinked: Story = {
  name: "Agent details with link",
  args: { state: "agent-linked" },
};

export const AgentDetailsPlain: Story = {
  name: "Agent details plain name",
  args: { state: "agent-plain" },
};

export const AgentsWithoutReadableStates: Story = {
  name: "Agents without readable states",
  args: { state: "agents-quiet" },
};

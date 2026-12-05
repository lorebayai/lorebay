import { world } from "@lorebay/ui/story-data";
import { useContext } from "react";
import { expect, userEvent, within } from "storybook/test";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { sharedFrame } from "../../../../sample/frame";
import { sampleBases } from "../../../../sample/ways-in";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import { sampleReader } from "../../../../sample/story-account";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import { useSpaceStorySession } from "../../../../sample/story-session";
import { personalFirstSpaceStory } from "../../../../sample/personal-first-space-story";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { SpaceSettingsStory } from "../../../../sample/space-settings-story";

const meta = {
  title: "Spaces/Spaces/Space settings",
  component: SpaceSettingsStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceSettingsStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Access: Story = {
  name: "Access choices",
  args: { state: "access" },
};

export const AccessPhone: Story = {
  name: "Access choices on a phone",
  args: { state: "access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressTaken: Story = {
  name: "Address already taken",
  args: { state: "address-taken" },
};

export const AddressTakenPhone: Story = {
  name: "Address already taken on a phone",
  args: { state: "address-taken", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Admin: Story = { name: "Space admin", args: { state: "admin" } };

export const AdminPhone: Story = {
  name: "Space admin on a phone",
  args: { state: "admin", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Advanced: Story = {
  name: "Advanced",
  args: { state: "advanced" },
};

export const AdvancedPhone: Story = {
  name: "Advanced on a phone",
  args: { state: "advanced", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Agents: Story = {
  name: "Connect a tool",
  args: { state: "agents" },
};

export const AgentsPhone: Story = {
  name: "Connect a tool on a phone",
  args: { state: "agents", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archive: Story = { name: "Archive", args: { state: "archive" } };

export const ArchivePhone: Story = {
  name: "Archive on a phone",
  args: { state: "archive", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archived: Story = {
  name: "Archived",
  args: { state: "archived" },
};

export const ArchivedPhone: Story = {
  name: "Archived on a phone",
  args: { state: "archived", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Contributor: Story = {
  name: "Contributor",
  args: { state: "contributor" },
};

export const ContributorPhone: Story = {
  name: "Contributor on a phone",
  args: { state: "contributor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = { name: "General", args: { state: "default" } };

export const DefaultPhone: Story = {
  name: "General on a phone",
  args: { state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Delete: Story = { name: "Delete", args: { state: "delete" } };

export const DeletePhone: Story = {
  name: "Delete on a phone",
  args: { state: "delete", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Deleted: Story = { name: "Deleted", args: { state: "deleted" } };

export const DeletedPhone: Story = {
  name: "Deleted on a phone",
  args: { state: "deleted", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditingName: Story = {
  name: "Editing the space name",
  args: { state: "editing-name" },
};

export const EditingNamePhone: Story = {
  name: "Editing the space name on a phone",
  args: { state: "editing-name", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewAgent: Story = {
  name: "New agent waits for an OK",
  args: { state: "new-agent" },
};

export const NewAgentPhone: Story = {
  name: "New agent waits for an OK on a phone",
  args: { state: "new-agent", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewCode: Story = {
  name: "Make a new join code",
  args: { state: "new-code" },
};

export const NewCodePhone: Story = {
  name: "Make a new join code on a phone",
  args: { state: "new-code", phone: true },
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

export const NotFound: Story = {
  name: "Not found",
  args: { state: "not-found" },
};

export const NotFoundPhone: Story = {
  name: "Not found on a phone",
  args: { state: "not-found", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Offline: Story = { name: "Offline", args: { state: "offline" } };

export const OfflinePhone: Story = {
  name: "Offline on a phone",
  args: { state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ReadOnly: Story = {
  name: "Read-only hold",
  args: { state: "read-only" },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only hold on a phone",
  args: { state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = { name: "Viewer", args: { state: "viewer" } };

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { state: "viewer", phone: true },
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

export const SpaceSettings: Story = {
  name: "Space settings",
  args: { state: "default" },
};

export const ArchiveASpace: Story = {
  name: "Archive a space",
  args: { state: "archive" },
};

export const DeleteASpace: Story = {
  name: "Delete a space",
  args: { state: "delete" },
};

export const PersonalAccount: Story = {
  name: "Space settings in a personal namespace",
  args: { state: "personal" },
};

export const PersonalAccountPhone: Story = {
  name: "Space settings in a personal namespace on a phone",
  args: { state: "personal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalAdvanced: Story = {
  name: "Advanced in a personal namespace",
  args: { state: "personal-advanced" },
};

export const PersonalAdvancedPhone: Story = {
  name: "Advanced in a personal namespace on a phone",
  args: { state: "personal-advanced", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalFirstSpace: Story = {
  ...personalFirstSpaceStory(
    "settings",
    "Settings of a personal namespace’s first space",
  ),
  name: "Settings of a personal namespace’s first space",
};

export const PersonalFirstSpacePhone: Story = {
  ...personalFirstSpaceStory(
    "settings",
    "Settings of a personal namespace’s first space",
    true,
  ),
  name: "Settings of a personal namespace’s first space on a phone",
};

function RoutedSettings({ mounted = false }: { mounted?: boolean }) {
  const base = useContext(FrameWebBase);
  const session = useSpaceStorySession();
  const href = routePath("space_settings", {
    namespace: world.org.slug,
    space: "crew",
  });
  const reader = sampleReader(sharedFrame.viewer, undefined, "crew");
  const [destination, navigate] = useSpaceStoryNavigation(href);
  return (
    <FrameWebBase.Provider value={mounted ? "/rowanfield" : base}>
      <SpaceStoryDestination
        href={destination ?? href}
        phone={false}
        session={session}
        signedIn={reader}
        navigate={navigate}
        onBack={() => {
          navigate(href);
        }}
      />
    </FrameWebBase.Provider>
  );
}

export const RoutedNamespace: Story = {
  name: "Settings in the org namespace",
  render: () => <RoutedSettings mounted />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await expect(
      await page.findByRole("heading", { name: "Space settings" }),
    ).toBeVisible();
    await expect(
      await page.findByText("Rowanfield", { exact: true }),
    ).toBeVisible();
    const areas = within(page.getByRole("navigation", { name: "Areas" }));
    await expect(areas.getByRole("link", { name: "Home" })).toHaveAttribute(
      "href",
      basedRouteHref("/rowanfield", "home"),
    );
  },
};

async function archiveCrew(canvas: HTMLElement) {
  const page = within(canvas.ownerDocument.body);
  await userEvent.click(await page.findByRole("button", { name: "Archive…" }));
  await userEvent.click(
    await page.findByRole("button", { name: "Archive the space" }),
  );
  await expect(
    await page.findByRole("button", { name: "Restore" }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: "Delete…" })).toBeVisible();
}

export const RoutedRestore: Story = {
  name: "Archived space can be restored by its Owner",
  render: () => <RoutedSettings />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await archiveCrew(canvasElement);
    await userEvent.click(page.getByRole("button", { name: "Restore" }));
    await expect(
      await page.findByRole("button", { name: "Archive…" }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: "Delete…" }),
    ).not.toBeInTheDocument();
  },
};

export const RoutedDelete: Story = {
  name: "Archived space can be deleted by its Owner",
  render: () => <RoutedSettings mounted />,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await archiveCrew(canvasElement);
    await userEvent.click(page.getByRole("button", { name: "Delete…" }));
    const confirmation = within(
      await page.findByRole("alertdialog", {
        name: "Delete Crew launch for good?",
      }),
    );
    await userEvent.type(
      confirmation.getByRole("textbox", { name: "Space name" }),
      "Crew launch",
    );
    await userEvent.click(
      confirmation.getByRole("button", { name: "Delete for good" }),
    );
    await expect(
      page.queryByRole("button", { name: "Restore" }),
    ).not.toBeInTheDocument();
    await expect(
      page.queryByRole("button", { name: "Archive…" }),
    ).not.toBeInTheDocument();
  },
};

export const JoinPromptCopyRefused: Story = {
  name: "Settings join prompt copy refused",
  args: { state: "default" },
  beforeEach: refuseClipboard,
  async play({ canvasElement }) {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole("button", { name: "Copy" }));
    await expect(await page.findByLabelText("Text to copy")).toHaveTextContent(
      `Join Crew launch in Rowanfield. Use ${sampleBases.mcp}/${world.org.slug}`,
    );
  },
};

import { Button } from "@lorebay/ui/button";
import { useContext, useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { crewJoinPrompt } from "../../../../sample/crew-join-prompt";
import { MembersStory } from "../../../../sample/members-story";
import { SampleRouteScope } from "../../../../sample/sample-destination";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../../../../sample/story-session";
import { requiredFixture } from "../../../../sample/required-fixture";
import { world } from "@lorebay/ui/story-data";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import { basedRouteHref } from "../../../../shell/route-navigation";
import { sharedFrame } from "../../../../sample/frame";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
} from "../../../../sample/space-story-route";
import {
  sampleReader,
  storySpaceMembership,
} from "../../../../sample/story-account";
import { framePerson } from "../../../../sample/space-access";
import { refuseClipboard } from "../../../../sample/story-clipboard";
import { personalFirstSpaceStory } from "../../../../sample/personal-first-space-story";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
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
  args: {
    state: "access",
    visibilityConfirmNotice: (
      <SlotPlaceholder name="visibilityConfirmNotice" layout="block" />
    ),
  },
};

export const AccessPhone: Story = {
  name: "Access choices on a phone",
  args: { initialPhoneSection: "access", state: "access", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AddressTaken: Story = {
  name: "Address already taken",
  args: { state: "address-taken" },
};

export const AddressTakenPhone: Story = {
  name: "Address already taken on a phone",
  args: {
    initialPhoneSection: "advanced",
    state: "address-taken",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Admin: Story = { name: "Space admin", args: { state: "admin" } };

export const AdminPhone: Story = {
  name: "Space admin on a phone",
  args: { initialPhoneSection: "identity", state: "admin", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Advanced: Story = {
  name: "Advanced",
  args: {
    state: "advanced",
    spaceAdvancedSettings: (
      <SlotPlaceholder name="spaceAdvancedSettings" layout="block" />
    ),
  },
};

export const AdvancedPhone: Story = {
  name: "Advanced on a phone",
  args: { initialPhoneSection: "advanced", state: "advanced", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const HealthThresholds: Story = {
  name: "Advanced with health thresholds",
  args: { state: "health-thresholds" },
};

export const ResetLongValue: Story = {
  name: "Reset beside a long value",
  args: { state: "reset-long-value" },
};

export const Agents: Story = {
  name: "Connect a tool",
  args: { state: "agents" },
};

export const AgentsPhone: Story = {
  name: "Connect a tool on a phone",
  args: { initialPhoneSection: "advanced", state: "agents", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archive: Story = { name: "Archive", args: { state: "archive" } };

export const ArchivePhone: Story = {
  name: "Archive on a phone",
  args: { initialPhoneSection: "end-space", state: "archive", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Archived: Story = {
  name: "Archived",
  args: { state: "archived" },
};

export const ArchivedPhone: Story = {
  name: "Archived on a phone",
  args: { initialPhoneSection: "end-space", state: "archived", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Contributor: Story = {
  name: "Contributor",
  args: { state: "contributor" },
};

export const ContributorPhone: Story = {
  name: "Contributor on a phone",
  args: { initialPhoneSection: "identity", state: "contributor", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Default: Story = { name: "General", args: { state: "default" } };

export const DefaultPhone: Story = {
  name: "General on a phone",
  args: { initialPhoneSection: "identity", state: "default", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Delete: Story = { name: "Delete", args: { state: "delete" } };

export const DeletePhone: Story = {
  name: "Delete on a phone",
  args: { initialPhoneSection: "end-space", state: "delete", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Deleted: Story = { name: "Deleted", args: { state: "deleted" } };

export const DeletedPhone: Story = {
  name: "Deleted on a phone",
  args: { initialPhoneSection: "identity", state: "deleted", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const EditingName: Story = {
  name: "Editing the space name",
  args: { state: "editing-name" },
};

export const EditingNamePhone: Story = {
  name: "Editing the space name on a phone",
  args: { initialPhoneSection: "identity", state: "editing-name", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ComposingAtNameLimit: Story = {
  args: { state: "editing-name" },
  async play({ canvas }) {
    const name = canvas.getByRole("textbox", { name: "Space name" });
    const setValue = Object.getOwnPropertyDescriptor(
      HTMLInputElement.prototype,
      "value",
    )?.set?.bind(name);
    if (!setValue) throw new Error("Expected the native input value setter.");
    // Dispatch the composition and input events in the same browser task.
    const input = (value: string) => {
      setValue(value);
      name.dispatchEvent(new InputEvent("input", { bubbles: true }));
    };
    function composition(type: "compositionstart" | "compositionend") {
      name.dispatchEvent(new CompositionEvent(type, { bubbles: true }));
    }
    async function expectName(value: string) {
      await waitFor(async () => {
        await expect(name).toHaveValue(value);
      });
    }
    const prefix = "𠀀".repeat(99);
    input(prefix + "望");
    await expectName(prefix + "望");

    composition("compositionstart");
    input(prefix + "望\u{E0100}");
    composition("compositionend");
    await expectName(prefix + "望");

    composition("compositionstart");
    input(prefix + "望字");
    setValue(prefix + "望");
    composition("compositionend");
    await expectName(prefix + "望");

    input(prefix);
    await expectName(prefix);
    composition("compositionstart");
    input(prefix + "yanjiusuo");
    await expectName(prefix + "yanjiusuo");
    composition("compositionend");
    input(prefix + "研究");
    await expectName(prefix + "研");

    const shorter = "𠀀".repeat(98);
    input(shorter + "👩👨");
    await expectName(shorter + "👩👨");
    input(shorter + "👩‍👨");
    await expectName(shorter + "👩👨");
  },
};

async function checkExportDialog(
  canvas: HTMLElement,
  target: { button: string } | { text: string },
) {
  const page = within(canvas.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", { name: "Open Advanced" }),
  );
  await userEvent.click(await page.findByRole("button", { name: "Export…" }));
  const dialog = await page.findByRole("dialog", {
    name: "Export \u2068Crew launch\u2069?",
  });
  await waitFor(async () => {
    await expect(dialog).toBeVisible();
    const view = within(dialog);
    await expect(
      "button" in target
        ? view.getByRole("button", { name: target.button })
        : view.getByText(target.text),
    ).toBeVisible();
  });
  await userEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
}

export const ExportIdle: Story = {
  name: "Export · none running",
  args: { state: "export-idle" },
  play: ({ canvasElement }) =>
    checkExportDialog(canvasElement, { button: "Start the export" }),
};

export const ExportIdlePhone: Story = {
  name: "Export · none running on a phone",
  args: { initialPhoneSection: "advanced", state: "export-idle", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ExportRunning: Story = {
  name: "Export · running",
  args: { state: "export-running" },
};

export const ExportRunningPhone: Story = {
  name: "Export · running on a phone",
  args: {
    initialPhoneSection: "advanced",
    state: "export-running",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ExportReady: Story = {
  name: "Export · ready",
  args: { state: "export-ready" },
  play: ({ canvasElement }) =>
    checkExportDialog(canvasElement, {
      text: "Replaces the ready export.",
    }),
};

export const ExportReadyPhone: Story = {
  name: "Export · ready on a phone",
  args: { initialPhoneSection: "advanced", state: "export-ready", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ExportOther: Story = {
  name: "Export · started by someone else",
  args: { state: "export-other" },
};

export const ExportOtherPhone: Story = {
  name: "Export · started by someone else on a phone",
  args: { initialPhoneSection: "advanced", state: "export-other", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Loading: Story = { name: "Loading", args: { state: "loading" } };

export const LoadingPhone: Story = {
  name: "Loading on a phone",
  args: { initialPhoneSection: "identity", state: "loading", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewAgent: Story = {
  name: "New agent waits for an OK",
  args: { state: "new-agent" },
};

export const NewAgentPhone: Story = {
  name: "New agent waits for an OK on a phone",
  args: { initialPhoneSection: "access", state: "new-agent", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NewCode: Story = {
  name: "Make a new join code",
  args: { state: "new-code" },
};

export const NewCodePhone: Story = {
  name: "Make a new join code on a phone",
  args: { initialPhoneSection: "advanced", state: "new-code", phone: true },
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
  args: { initialPhoneSection: "identity", state: "offline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Phone: Story = {
  name: "Phone",
  args: { state: "phone", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const MakePrivateOnAPhone: Story = {
  name: "Make Private on a phone",
  args: { state: "access", phone: true, initialPhoneSection: "access" },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("radio", { name: "Private" }),
    );
    await userEvent.click(await canvas.findByRole("button", { name: "Save" }));
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog", {
      name: "Make Crew launch Private?",
    });
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
      await expect(
        within(dialog).getByRole("button", { name: "Make Private" }),
      ).toBeVisible();
    });
  },
};

export const ReadOnly: Story = {
  name: "Read-only hold",
  args: {
    state: "read-only",
    spaceBanner: <SlotPlaceholder name="spaceBanner" layout="block" />,
  },
};

export const ReadOnlyPhone: Story = {
  name: "Read-only hold on a phone",
  args: { initialPhoneSection: "identity", state: "read-only", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = { name: "Viewer", args: { state: "viewer" } };

export const ViewerPhone: Story = {
  name: "Viewer on a phone",
  args: { initialPhoneSection: "identity", state: "viewer", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = {
  name: "Worst case",
  args: { state: "worst-case" },
};

export const WorstCasePhone: Story = {
  name: "Worst case on a phone",
  args: { initialPhoneSection: "identity", state: "worst-case", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SpaceSettings: Story = {
  name: "Space settings",
  args: { state: "default" },
};

export const AsServed: Story = {
  name: "Space settings, as served",
  args: { state: "as-served" },
};

export const AsServedPhone: Story = {
  name: "Space settings, as served on a phone",
  args: { initialPhoneSection: "identity", state: "as-served", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ArchiveASpace: Story = {
  name: "Archive a space",
  args: { state: "archive" },
};

const expectChanged: NonNullable<Story["play"]> = async ({ canvasElement }) => {
  const page = within(canvasElement.ownerDocument.body);
  await waitFor(async () => {
    await expect(
      page.getByText("This changed since you opened it."),
    ).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Archive the space" }),
    ).toBeVisible();
  });
};

export const ArchiveChanged: Story = {
  name: "Archive, changed since it was opened",
  args: { state: "archive-changed" },
  play: expectChanged,
};

export const ArchiveChangedPhone: Story = {
  name: "Archive, changed since it was opened, on a phone",
  args: {
    initialPhoneSection: "end-space",
    state: "archive-changed",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: expectChanged,
};

export const DeleteASpace: Story = {
  name: "Delete a space",
  args: { state: "delete" },
};

export const PersonalNamespace: Story = {
  name: "Space settings in a personal namespace",
  args: { state: "personal" },
};

export const PersonalNamespacePhone: Story = {
  name: "Space settings in a personal namespace on a phone",
  args: { initialPhoneSection: "identity", state: "personal", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PersonalAdvanced: Story = {
  name: "Advanced in a personal namespace",
  args: { state: "personal-advanced" },
};

export const PersonalAdvancedPhone: Story = {
  name: "Advanced in a personal namespace on a phone",
  args: {
    initialPhoneSection: "advanced",
    state: "personal-advanced",
    phone: true,
  },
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
      await page.findByRole("heading", { name: "Settings" }),
    ).toBeVisible();
    const areas = within(page.getByRole("navigation", { name: "Areas" }));
    await expect(
      await areas.findByText("Rowanfield", { exact: true }),
    ).toBeVisible();
    await expect(areas.getByRole("link", { name: "Home" })).toHaveAttribute(
      "href",
      basedRouteHref("/rowanfield", "home"),
    );
  },
};

async function archiveCrew(canvas: HTMLElement) {
  const page = within(canvas.ownerDocument.body);
  await userEvent.click(
    await page.findByRole("button", { name: "Open End this space" }),
  );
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
    await userEvent.click(
      await page.findByRole("button", { name: "Copy prompt" }),
    );
    await expect(await page.findByLabelText("Text to copy")).toHaveTextContent(
      `Please join my Lorebay space crew-launch in ${world.org.slug}`,
    );
  },
};

type HeldWrite = {
  text: string;
  resolve: () => void;
  reject: (error: Error) => void;
};
const writes: HeldWrite[] = [];
function holdJoinClipboard() {
  writes.length = 0;
  const previous = Object.getOwnPropertyDescriptor(navigator, "clipboard");
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: {
      writeText(text: string) {
        return new Promise<void>((resolve, reject) =>
          writes.push({ text, resolve, reject }),
        );
      },
    },
  });
  return () => {
    if (previous) Object.defineProperty(navigator, "clipboard", previous);
    else Reflect.deleteProperty(navigator, "clipboard");
  };
}

export const RotateJoinPrompt: Story = {
  name: "Settings and Search issue the same rotated Crew join prompt",
  render: () => <RoutedSettings mounted />,
  beforeEach: holdJoinClipboard,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const copy = await page.findByRole("button", { name: /^Copy prompt$/u });
    await userEvent.click(copy);
    await userEvent.click(copy);
    await waitFor(async () => expect(writes).toHaveLength(2));
    await expect(writes.map(({ text }) => text)).toEqual([
      crewJoinPrompt(),
      crewJoinPrompt(),
    ]);
    await userEvent.click(
      await page.findByRole("button", { name: "Open Advanced" }),
    );
    await userEvent.click(
      await page.findByRole("button", { name: "Make a new join code" }),
    );
    const confirmation = within(
      await page.findByRole("dialog", { name: "Make a new join code?" }),
    );
    await userEvent.click(
      confirmation.getByRole("button", { name: "Make a new join code" }),
    );
    await expect(
      await page.findByText("crew-63h", { exact: true }),
    ).toBeVisible();
    requiredFixture(writes[0], "Old Settings clipboard success").resolve();
    requiredFixture(writes[1], "Old Settings clipboard refusal").reject(
      new Error("Clipboard refused"),
    );
    await expect(
      page.getByRole("button", { name: /^Copy prompt$/u }),
    ).toBeVisible();
    await expect(
      page.queryByRole("button", { name: /^Copied$/u }),
    ).not.toBeInTheDocument();
    await expect(page.queryByLabelText("Text to copy")).not.toBeInTheDocument();

    const currentPrompt = crewJoinPrompt({ name: "Crew launch", code: 1 });
    await userEvent.click(page.getByRole("button", { name: /^Copy prompt$/u }));
    await waitFor(async () => expect(writes).toHaveLength(3));
    const current = requiredFixture(
      writes[2],
      "Current Settings clipboard attempt",
    );
    await expect(current.text).toBe(currentPrompt);
    current.resolve();
    await expect(
      await page.findByRole("button", { name: /^Copied$/u }),
    ).toBeVisible();

    await userEvent.click(page.getByRole("button", { name: /^Search$/u }));
    await userEvent.type(
      await page.findByRole("combobox"),
      "Copy the join prompt",
    );
    await userEvent.click(
      await page.findByRole("option", { name: /Copy the join prompt/u }),
    );
    await waitFor(async () => expect(writes).toHaveLength(4));
    const palette = requiredFixture(
      writes[3],
      "Current Search clipboard attempt",
    );
    await expect(palette.text).toBe(currentPrompt);
    palette.reject(new Error("Clipboard refused"));
    await expect(await page.findByLabelText("Join prompt")).toHaveTextContent(
      "with code crew-63h",
    );
  },
};

function MembersJoinVisit() {
  const session = useSpaceStorySession();
  const [present, setPresent] = useState(true);
  const [accepted, setAccepted] = useState<readonly string[]>([]);
  return (
    <SpaceStorySession.Provider value={session}>
      <Button
        onClick={() => {
          setPresent((open) => !open);
        }}
      >
        {present ? "Withhold Members" : "Restore Members"}
      </Button>
      <output aria-label="Member copy receipts">{accepted.join("\n")}</output>
      <output aria-label="Member copy receipt count">{accepted.length}</output>
      <SampleRouteScope.Provider
        value={{
          restrictedTo: present ? ["space", "space_members"] : ["space"],
        }}
      >
        <MembersStory
          state="default"
          phone
          onCopyPrompt={(prompt) => {
            setAccepted((prior) => [...prior, prompt]);
          }}
        />
      </SampleRouteScope.Provider>
    </SpaceStorySession.Provider>
  );
}

export const MembersJoinPromptAfterRevocation: Story = {
  name: "A successful Member copy reports its original prompt after revocation",
  render: () => <MembersJoinVisit />,
  globals: { viewport: { value: "phone", isRotated: false } },
  beforeEach: holdJoinClipboard,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    async function copyMemberJoinPrompt() {
      await userEvent.click(
        await page.findByRole("button", { name: "Membership actions" }),
      );
      await userEvent.click(
        await page.findByRole("menuitem", { name: "Copy the join prompt" }),
      );
    }
    const count = page.getByLabelText("Member copy receipt count");
    const receipts = page.getByLabelText("Member copy receipts");
    const phrase = crewJoinPrompt();
    await copyMemberJoinPrompt();
    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(2));
    await userEvent.click(
      page.getByRole("button", { name: "Withhold Members" }),
    );
    const refused = requiredFixture(writes[0], "Retired clipboard refusal");
    const succeeded = requiredFixture(writes[1], "Retired clipboard success");
    await expect([refused.text, succeeded.text]).toEqual([phrase, phrase]);
    refused.reject(new Error("Clipboard refused"));
    await expect(count).toHaveTextContent(/^0$/u);
    await expect(receipts.textContent).toBe("");
    await expect(
      page.queryByLabelText("Join prompt to copy by hand"),
    ).not.toBeInTheDocument();
    succeeded.resolve();
    await waitFor(async () => expect(count).toHaveTextContent(/^1$/u));
    await expect(receipts.textContent).toBe(phrase);
    await userEvent.click(
      page.getByRole("button", { name: "Restore Members" }),
    );
    await expect(
      page.queryByLabelText("Join prompt to copy by hand"),
    ).not.toBeInTheDocument();
    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(3));
    requiredFixture(writes[2], "Current Member clipboard refusal").reject(
      new Error("Clipboard refused"),
    );
    await expect(
      (await page.findByLabelText("Join prompt to copy by hand")).textContent,
    ).toBe(phrase);
    await waitFor(async () =>
      expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        phrase,
      ),
    );
    await expect(count).toHaveTextContent(/^1$/u);
    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(4));
    requiredFixture(writes[3], "Current Member clipboard retry").resolve();
    await waitFor(async () => expect(count).toHaveTextContent(/^2$/u));
    await expect(
      page.queryByLabelText("Join prompt to copy by hand"),
    ).not.toBeInTheDocument();
    await expect(receipts.textContent).toBe([phrase, phrase].join("\n"));
  },
};

function ReboundMembersReader() {
  const session = useSpaceStorySession();
  const [readerId, setReaderId] = useState<"elena" | "priya">("elena");
  const [receipts, setReceipts] = useState<
    readonly { reader: string; prompt: string }[]
  >([]);
  const viewer = requiredFixture(framePerson(readerId), "Crew reader");
  const signedIn = requiredFixture(
    sampleReader(viewer, undefined, "crew"),
    "Signed-in reader",
  );
  const access = requiredFixture(
    storySpaceMembership(session, signedIn, "crew"),
    "Crew membership",
  );
  return (
    <SpaceStorySession.Provider value={session}>
      <Button
        onClick={() => {
          setReaderId("priya");
        }}
      >
        View as Priya Nair
      </Button>
      <output aria-label="Current Crew reader">{viewer.name}</output>
      <output aria-label="Elena Ortiz copy receipt">
        {receipts
          .filter(({ reader }) => reader === "elena")
          .map(({ prompt }) => prompt)
          .join("\n")}
      </output>
      <output aria-label="Priya Nair copy receipt">
        {receipts
          .filter(({ reader }) => reader === "priya")
          .map(({ prompt }) => prompt)
          .join("\n")}
      </output>
      <output aria-label="Member copy receipt count">{receipts.length}</output>
      <MembersStory
        state="default"
        access={access}
        session={session.members}
        phone
        onCopyPrompt={(prompt) => {
          setReceipts((previous) => [
            ...previous,
            { reader: readerId, prompt },
          ]);
        }}
      />
    </SpaceStorySession.Provider>
  );
}

export const MembersJoinPromptAfterReaderChange: Story = {
  name: "A Member copy remains bound to its original reader",
  render: () => <ReboundMembersReader />,
  globals: { viewport: { value: "phone", isRotated: false } },
  beforeEach: holdJoinClipboard,
  async play({ canvasElement, userEvent }) {
    const page = within(canvasElement.ownerDocument.body);
    const menu = await page.findByRole("button", {
      name: "Membership actions",
    });
    const opener = page.getByLabelText("Elena Ortiz copy receipt");
    const current = page.getByLabelText("Priya Nair copy receipt");
    const count = page.getByLabelText("Member copy receipt count");
    const phrase = crewJoinPrompt();
    async function copyMemberJoinPrompt() {
      await userEvent.click(menu);
      await userEvent.click(
        await page.findByRole("menuitem", { name: "Copy the join prompt" }),
      );
    }

    await expect(page.getByLabelText("Current Crew reader")).toHaveTextContent(
      "Elena Ortiz",
    );
    await copyMemberJoinPrompt();
    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(2));
    const refused = requiredFixture(writes[0], "Elena’s clipboard refusal");
    const succeeded = requiredFixture(writes[1], "Elena’s clipboard success");
    await expect([refused.text, succeeded.text]).toEqual([phrase, phrase]);

    await userEvent.click(
      page.getByRole("button", { name: "View as Priya Nair" }),
    );
    await expect(page.getByLabelText("Current Crew reader")).toHaveTextContent(
      "Priya Nair",
    );
    await expect(page.getByRole("button", { name: "Membership actions" })).toBe(
      menu,
    );

    refused.reject(new Error("Clipboard refused"));
    await expect(count).toHaveTextContent(/^0$/u);
    await expect(
      page.queryByLabelText("Join prompt to copy by hand"),
    ).not.toBeInTheDocument();

    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(3));
    const priya = requiredFixture(writes[2], "Priya’s clipboard refusal");
    await expect(priya.text).toBe(phrase);
    priya.reject(new Error("Clipboard refused"));
    await expect(
      (await page.findByLabelText("Join prompt to copy by hand")).textContent,
    ).toBe(phrase);
    await waitFor(async () =>
      expect(canvasElement.ownerDocument.getSelection()?.toString()).toBe(
        phrase,
      ),
    );
    await expect(count).toHaveTextContent(/^0$/u);
    await expect(opener.textContent).toBe("");
    await expect(current.textContent).toBe("");

    succeeded.resolve();
    await waitFor(async () => expect(count).toHaveTextContent(/^1$/u));
    await expect(opener.textContent).toBe(phrase);
    await expect(current.textContent).toBe("");
    await expect(
      page.getByLabelText("Join prompt to copy by hand"),
    ).toBeInTheDocument();

    await copyMemberJoinPrompt();
    await waitFor(async () => expect(writes).toHaveLength(4));
    const retry = requiredFixture(writes[3], "Priya’s clipboard retry");
    await expect(retry.text).toBe(phrase);
    retry.resolve();
    await waitFor(async () => expect(count).toHaveTextContent(/^2$/u));
    await expect(
      page.queryByLabelText("Join prompt to copy by hand"),
    ).not.toBeInTheDocument();
    await expect(opener.textContent).toBe(phrase);
    await expect(current.textContent).toBe(phrase);
  },
};

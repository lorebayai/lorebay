import { useMedia } from "@lorebay/ui/goal-live-road";
import { settingsCompactViewport } from "../../../../shell/settings-frame";
import { sampleBases } from "../../../../sample/ways-in";
import { Button } from "@lorebay/ui/button";
import { useCallback, useState } from "react";
import { useDeletionPreview } from "../../../../shell/use-deletion-preview";
import { expect, waitFor, within } from "storybook/test";
import { accountProviders } from "../../../../sample/account";
import {
  deletionRefusalSample,
  deletionSample,
  profileAccount,
  profileExportHref,
  profileZones,
  worstProfile,
} from "../../../../sample/profile";
import { settingsStoryFrame } from "../../../../sample/settings";
import { ProfileView } from "./profile-view";
import type { Meta, StoryObj } from "@storybook/react-vite";
import type { ComponentProps } from "react";
import { ProfileStory } from "../../../../sample/me-page";
import { everySurface } from "../../../../sample/frame";

const meta = {
  title: "Account/Accounts/Profile",
  component: ProfileStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ProfileStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  initial: ComponentProps<typeof ProfileStory>["initial"],
  phone = false,
): Story {
  return {
    args: { initial },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
    render: (args) => <ProfileStory key={args.initial} {...args} />,
  };
}

const reducedSections = new Set([
  "sign_in_security",
  "appearance",
  "tokens",
  "webhooks",
  "admin_links",
]);
const twoSections = new Set(
  [...everySurface].filter((surface) => !reducedSections.has(surface)),
);
export const ProfileTwoSections: Story = {
  name: "Profile, two sections",
  ...story("default"),
  args: { initial: "default", released: twoSections },
};
export const ProfileTwoSectionsPhone: Story = {
  name: "Profile, two sections on a phone",
  ...story("default", true),
  args: ProfileTwoSections.args,
};

export const Default: Story = {
  ...story("default"),
  name: "Profile, every section",
};
export const DefaultPhone: Story = {
  ...story("default", true),
  name: "Profile, every section on a phone",
};
export const DownloadRefused: Story = {
  ...story("default"),
  name: "An export download was refused",
  args: { initial: "default", downloadRefusal: "refused" },
};
export const DownloadRefusedPhone: Story = {
  ...story("default", true),
  name: "An export download was refused on a phone",
  args: DownloadRefused.args,
};
export const DownloadExpired: Story = {
  ...story("default"),
  name: "An expired export's link",
  args: { initial: "default", downloadRefusal: "expired" },
};
export const DownloadExpiredPhone: Story = {
  ...story("default", true),
  name: "An expired export's link on a phone",
  args: DownloadExpired.args,
};
export const DownloadVoided: Story = {
  ...story("default"),
  name: "A voided export's link",
  args: { initial: "default", downloadRefusal: "voided" },
};
export const DownloadVoidedPhone: Story = {
  ...story("default", true),
  name: "A voided export's link on a phone",
  args: DownloadVoided.args,
};
export const DownloadVoidedSpaceDeleted: Story = {
  ...story("default"),
  name: "A deleted space's voided export link",
  args: { initial: "default", downloadRefusal: "voided_space_deleted" },
};
export const DownloadVoidedSpaceDeletedPhone: Story = {
  ...story("default", true),
  name: "A deleted space's voided export link on a phone",
  args: DownloadVoidedSpaceDeleted.args,
};
export const EditingAName: Story = {
  ...story("editing"),
  name: "Editing a name",
};
export const EditingANamePhone: Story = {
  ...story("editing", true),
  name: "Editing a name on a phone",
};
export const ChangePhoto: Story = { ...story("photo"), name: "Change photo" };
export const ChangePhotoPhone: Story = {
  ...story("photo", true),
  name: "Change photo on a phone",
};
export const UsernameTaken: Story = {
  ...story("username-taken"),
  name: "Username taken",
};
export const UsernameTakenPhone: Story = {
  ...story("username-taken", true),
  name: "Username taken on a phone",
};
export const EmailChangePending: Story = {
  ...story("email-pending"),
  name: "Email change pending",
};
export const EmailChangePendingPhone: Story = {
  ...story("email-pending", true),
  name: "Email change pending on a phone",
};
export const EmailLinksSent: Story = {
  ...story("email-links-sent"),
  name: "Email change links sent",
};
export const EmailLinksSentPhone: Story = {
  ...story("email-links-sent", true),
  name: "Email change links sent on a phone",
};
export const OneEmailConfirmed: Story = {
  ...story("one-link"),
  name: "One email confirmed",
  args: { initial: "one-link", confirmBoth: true },
};
export const OneEmailConfirmedPhone: Story = {
  ...story("one-link", true),
  name: "One email confirmed on a phone",
  args: OneEmailConfirmed.args,
};
export const ChangeTimeZone: Story = {
  ...story("time-zone"),
  name: "Change time zone",
};
export const ChangeTimeZonePhone: Story = {
  ...story("time-zone", true),
  name: "Change time zone on a phone",
};
async function openAndSearchTimeZone({
  canvasElement,
  userEvent,
}: {
  canvasElement: HTMLElement;
  userEvent: {
    click: (target: Element) => Promise<void>;
    type: (target: Element, text: string) => Promise<void>;
  };
}) {
  const body = within(canvasElement.ownerDocument.body);
  const dialog = await body.findByRole("dialog", { name: /time zone/iu });
  const trigger = within(dialog).getByRole("button", {
    name: /Time zone/u,
  });
  await userEvent.click(trigger);
  const search = await body.findByRole("combobox", {
    name: "Find a time zone",
  });
  await userEvent.type(search, "tokyo");
  await expect(
    await body.findByRole("option", { name: /Tokyo, Asia/u }),
  ).toBeVisible();
  await expect(
    body.queryByRole("option", { name: /Berlin, Europe/u }),
  ).toBeNull();
}
export const SearchTimeZone: Story = {
  ...story("time-zone"),
  name: "Search time zone",
  play: openAndSearchTimeZone,
};
export const SearchTimeZonePhone: Story = {
  ...story("time-zone", true),
  name: "Search time zone on a phone",
  play: openAndSearchTimeZone,
};
export const DeviceTimeZoneChanged: Story = {
  ...story("time-zone-offer"),
  name: "Device time zone changed",
};
export const DeviceTimeZoneChangedPhone: Story = {
  ...story("time-zone-offer", true),
  name: "Device time zone changed on a phone",
};
export const DeleteYourAccount: Story = {
  ...story("delete-large"),
  name: "Delete your account",
};
export const DeleteYourAccountPhone: Story = {
  ...story("delete-large", true),
  name: "Delete your account on a phone",
};
const openDeletionChanges: NonNullable<Story["play"]> = async ({
  userEvent,
}) => {
  const page = within(document.body);
  const button = await page.findByRole("button", { name: /2 Spaces erased/u });
  await userEvent.click(button);
  await expect(
    page.getByRole("link", { name: "Export them first" }),
  ).toBeVisible();
};

export const DeleteYourAccountOpened: Story = {
  ...story("delete-large"),
  name: "Delete your account, opened",
  play: openDeletionChanges,
};
export const DeleteYourAccountOpenedPhone: Story = {
  ...story("delete-large", true),
  name: "Delete your account, opened on a phone",
  play: openDeletionChanges,
};
export const DeleteYourAccountSmall: Story = {
  ...story("delete-small"),
  name: "Delete your account with one agent",
};
export const DeleteYourAccountSmallPhone: Story = {
  ...story("delete-small", true),
  name: "Delete your account with one agent on a phone",
};
export const DeleteYourAccountLarge: Story = {
  ...story("delete-large"),
  name: "Delete your account with many effects",
  play: openDeletionChanges,
};
export const DeleteYourAccountLargePhone: Story = {
  ...story("delete-large", true),
  name: "Delete your account with many effects on a phone",
  play: openDeletionChanges,
};

export const OnlyOwner: Story = {
  ...story("only-owner"),
  name: "Held back by the server's rule",
  play: async () => {
    const [otherMembers, onlyMember] = deletionRefusalSample.orgs;
    const page = within(document.body);
    const waiting = within(await page.findByRole("alertdialog"));
    const links = await waiting.findAllByRole("link");
    await expect(links.map((link) => link.getAttribute("href"))).toEqual([
      `${sampleBases.web}/${otherMembers.slug}/settings/members`,
      `${sampleBases.web}/${onlyMember.slug}/settings`,
    ]);
    await expect(waiting.getAllByRole("button")).toHaveLength(1);
  },
};
export const OnlyOwnerPhone: Story = {
  ...OnlyOwner,
  ...story("only-owner", true),
  name: "Held back by the server's rule on a phone",
};
export const WorstCase: Story = {
  ...story("worst-case"),
  name: "Long name and email",
};
export const WorstCasePhone: Story = {
  ...story("worst-case", true),
  name: "Long name and email on a phone",
};
export const Loading: Story = { ...story("loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("loading", true),
  name: "Loading on a phone",
};
export const NotFound: Story = { ...story("unknown"), name: "Not found" };
export const NotFoundPhone: Story = {
  ...story("unknown", true),
  name: "Not found on a phone",
};
export const NoAccess: Story = { ...story("no-access"), name: "No access" };
export const NoAccessPhone: Story = {
  ...story("no-access", true),
  name: "No access on a phone",
};
export const Offline: Story = { ...story("offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("offline", true),
  name: "Offline on a phone",
};
export const OfflineCached: Story = {
  ...story("offline-cached"),
  name: "Offline · Last view",
};
export const OfflineCachedPhone: Story = {
  ...story("offline-cached", true),
  name: "Offline · Last view on a phone",
};
export const ChangeEmail: Story = {
  ...story("edit-email"),
  name: "Change email",
};
export const ChangeEmailPhone: Story = {
  ...story("edit-email", true),
  name: "Change email on a phone",
};
export const ChangeEmailBoth: Story = {
  ...story("edit-email"),
  name: "Change email · Both addresses",
  args: { initial: "edit-email", confirmBoth: true },
};
export const ChangeEmailBothPhone: Story = {
  ...story("edit-email", true),
  name: "Change email · Both addresses on a phone",
  args: ChangeEmailBoth.args,
};
export const EmailPendingBothReload: Story = {
  ...story("email-pending"),
  name: "Email change pending · Both addresses, after reload",
  args: { initial: "email-pending", confirmBoth: true },
};
export const EmailPendingBothReloadPhone: Story = {
  ...story("email-pending", true),
  name: "Email change pending · Both addresses, after reload on a phone",
  args: EmailPendingBothReload.args,
};
export const EmailExpired: Story = {
  ...story("email-expired"),
  name: "Email links expired",
};
export const EmailExpiredPhone: Story = {
  ...story("email-expired", true),
  name: "Email links expired on a phone",
};
export const EmailUpdated: Story = {
  ...story("email-confirmed"),
  name: "Email updated",
};
export const EmailUpdatedPhone: Story = {
  ...story("email-confirmed", true),
  name: "Email updated on a phone",
};
export const SavingAName: Story = {
  ...story("name-saving"),
  name: "Saving a name",
};
export const SavingANamePhone: Story = {
  ...story("name-saving", true),
  name: "Saving a name on a phone",
};
export const NameSaveFailed: Story = {
  ...story("name-error"),
  name: "Name save failed",
};
export const NameSaveFailedPhone: Story = {
  ...story("name-error", true),
  name: "Name save failed on a phone",
};
export const TimeZoneSaved: Story = {
  ...story("zone-updated"),
  name: "Time zone saved",
};
export const TimeZoneSavedPhone: Story = {
  ...story("zone-updated", true),
  name: "Time zone saved on a phone",
};
export const PhotoSending: Story = {
  ...story("photo-sending"),
  name: "Photo sending",
};
export const PhotoSendingPhone: Story = {
  ...story("photo-sending", true),
  name: "Photo sending on a phone",
};
export const PhotoNoConnection: Story = {
  ...story("photo-network"),
  name: "Photo connection failure",
};
export const PhotoNoConnectionPhone: Story = {
  ...story("photo-network", true),
  name: "Photo connection failure on a phone",
};
export const PhotoTooBig: Story = {
  ...story("photo-too-big"),
  name: "Photo too big",
};
export const PhotoSaveFailed: Story = {
  ...story("photo-error"),
  name: "Photo save failed",
};
export const PhotoSaveFailedPhone: Story = {
  ...story("photo-error", true),
  name: "Photo save failed on a phone",
};
export const DeleteWithRecentSignIn: Story = {
  ...story("delete-recent"),
  name: "Delete your account · Recent sign-in",
};
export const DeleteWithRecentSignInPhone: Story = {
  ...story("delete-recent", true),
  name: "Delete your account · Recent sign-in on a phone",
};
export const DeleteFailed: Story = {
  ...story("delete-failed"),
  name: "Account deletion failed",
};
export const DeleteFailedPhone: Story = {
  ...story("delete-failed", true),
  name: "Account deletion failed on a phone",
};
export const FreshSignIn: Story = {
  ...story("fresh-sign-in"),
  name: "Sign in to delete your account",
};
export const FreshSignInPhone: Story = {
  ...story("fresh-sign-in", true),
  name: "Delete your account sign-in on a phone",
};
export const FreshSignInTwoStep: Story = {
  ...story("fresh-sign-in-two-step"),
  name: "Sign in to delete your account · Two-step",
};
export const FreshSignInTwoStepPhone: Story = {
  ...story("fresh-sign-in-two-step", true),
  name: "Sign in to delete your account · Two-step on a phone",
};
export const Deleted: Story = {
  ...story("deleted"),
  name: "Your account is deleted",
};
export const DeletedPhone: Story = {
  ...story("deleted", true),
  name: "Your account is deleted on a phone",
};

export const MeOnAPhone: Story = {
  ...story("me-index", true),
  name: "Me on a phone",
};

function DeletionScopeStory() {
  const storyCompact = useMedia(settingsCompactViewport);

  const [account, setAccount] = useState(profileAccount);
  const [opening, setOpening] = useState(() =>
    deletionSample(profileAccount, true),
  );
  const [refused, setRefused] = useState(false);
  const [receipt, setReceipt] = useState("");
  const frame = settingsStoryFrame(undefined, {
    onNavigate: () => {},
    singleKeyShortcuts: false,
    onSingleKeyShortcutsChange: () => {},
  });
  return (
    <>
      <nav aria-label="Preview controls">
        <Button
          onClick={() => {
            setAccount(
              account === profileAccount ? worstProfile : profileAccount,
            );
          }}
        >
          Switch account
        </Button>
        <Button
          onClick={() => {
            setOpening(deletionSample(account, true));
          }}
        >
          Open this account’s deletion
        </Button>
        <Button
          onClick={() => {
            setRefused(true);
          }}
        >
          Apply the server’s deletion rule
        </Button>
      </nav>
      <output aria-label="Accepted deletion subject">{receipt}</output>
      <ProfileView
        compact={storyCompact}
        state="fresh-sign-in"
        account={account}
        deletion={opening}
        deletionRefusal={
          refused ? "The server’s rule holds back account deletion." : undefined
        }
        frame={frame}
        webBase={sampleBases.web}
        providers={[accountProviders.google]}
        onCancel={() => {
          setReceipt("Returned to Profile");
        }}
        onSubmit={() => {
          setReceipt(opening.confirmation);
        }}
        onProvider={() => {
          setReceipt(opening.confirmation);
        }}
      />
    </>
  );
}

export const DeletionScope: Story = {
  args: { initial: "fresh-sign-in" },
  name: "Account changes during deletion confirmation",
  render: () => <DeletionScopeStory />,
  play: async ({ canvas, userEvent }) => {
    const signIn = { name: "Sign in and delete" };
    await expect(await canvas.findByRole("button", signIn)).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Switch account" }),
    );
    await expect(canvas.queryByRole("button", signIn)).toBeNull();
    await expect(
      canvas.getByRole("button", { name: "Back to Profile" }),
    ).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Switch account" }),
    );
    await expect(await canvas.findByRole("button", signIn)).toBeVisible();
    await userEvent.click(
      canvas.getByRole("button", { name: "Switch account" }),
    );
    await expect(canvas.queryByRole("button", signIn)).toBeNull();
    await userEvent.click(
      canvas.getByRole("button", { name: "Open this account’s deletion" }),
    );
    await userEvent.type(
      await canvas.findByLabelText("Password"),
      "walnut-harbor-9",
    );
    await userEvent.click(canvas.getByRole("button", signIn));
    await expect(
      canvas.getByLabelText("Accepted deletion subject"),
    ).toHaveTextContent(worstProfile.email);
    await userEvent.click(
      canvas.getByRole("button", { name: "Apply the server’s deletion rule" }),
    );
    await expect(canvas.queryByRole("button", signIn)).toBeNull();
  },
};

export const DeletionTyped: Story = {
  ...story("delete-recent-large"),
  name: "Delete your account, email typed",
  play: async ({ userEvent, canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.type(
      await page.findByRole("textbox", { name: /^Type /u }),
      profileAccount.email,
    );
    await expect(
      page.getByRole("button", { name: /^Delete account$/u }),
    ).toBeEnabled();
  },
};

export const DeletionEmpty: Story = {
  ...story("delete-recent"),
  name: "Delete your account with no losses",
  args: { initial: "delete-recent", deletionSize: "empty" },
};

export const DeletionLargeCounts: Story = {
  ...story("delete-recent-large"),
  name: "Delete your account with a large count and long email",
  args: { initial: "delete-recent-large", deletionSize: "large-counts" },
};

export const DeletionOverflow: Story = {
  ...story("delete-recent-large"),
  name: "Delete an account with work that needs a new agent",
  args: { initial: "delete-recent-large", deletionSize: "overflow" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /1 Request withdrawn/u }),
    );
    await expect(
      page.getByText("Needs an agent", { exact: true }),
    ).toBeVisible();
  },
};

export const DeletionPrivateWithdrawals: Story = {
  ...story("delete-recent-large"),
  name: "Delete an account with unnamed private withdrawals",
  args: { initial: "delete-recent-large", deletionSize: "private-withdrawals" },
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(
      await page.findByRole("button", { name: /1 Task canceled/u }),
    );
    const row = page
      .getByText("In private spaces", { exact: true })
      .closest("li");
    if (!row) throw new Error("Private losses should share one list item.");
    const privateLosses = within(row);
    await expect(
      privateLosses.getByText("1 task", { exact: true }),
    ).toBeVisible();
    await expect(
      privateLosses.getByText("5 requests", { exact: true }),
    ).toBeVisible();
    await expect(row).toHaveTextContent(
      /1.*Task canceled.*5.*Requests withdrawn/u,
    );
  },
};

export const DeletionWorking: Story = {
  ...DeletionTyped,
  name: "Account deletion in progress",
  args: { initial: "delete-recent-large", keepDeleting: true },
  play: async (context) => {
    await DeletionTyped.play?.(context);
    const page = within(context.canvasElement.ownerDocument.body);
    await context.userEvent.click(
      page.getByRole("button", { name: /^Delete account$/u }),
    );
    await expect(
      page.getByRole("button", { name: "Deleting your account…" }),
    ).toHaveAttribute("aria-busy", "true");
  },
};

function DeletionReturnStory({
  start,
  fail,
  keepSolo,
}: {
  start: number;
  fail?: boolean;
  keepSolo?: boolean;
}) {
  const compact = useMedia(settingsCompactViewport);
  const [remaining, setRemaining] = useState(start);
  const [readFailed, setReadFailed] = useState(false);
  const [deletion] = useState(() =>
    deletionSample(profileAccount, false, "large"),
  );
  const [panel, setPanel] = useState<"delete" | null>("delete");
  const refresh = useCallback(() => {
    if (fail) setReadFailed(true);
    else setRemaining((count) => Math.max(0, count - 1));
  }, [fail]);
  const [one] = useState(() =>
    deletionRefusalSample.orgs.slice(keepSolo ? 1 : 0, keepSolo ? 2 : 1),
  );
  const orgs =
    remaining === 2
      ? deletionRefusalSample.orgs
      : remaining === 1
        ? one
        : undefined;
  const preview = useDeletionPreview(
    profileAccount.id,
    readFailed
      ? { deletionReadFailed: true }
      : {
          deletion,
          deletionRefusal: orgs && deletionRefusalSample.sentence,
          deletionRefusalOrgs: orgs,
        },
    panel === "delete",
    refresh,
  );
  const frame = settingsStoryFrame(undefined, {
    onNavigate: () => {},
    singleKeyShortcuts: false,
    onSingleKeyShortcutsChange: () => {},
  });
  return (
    <ProfileView
      frame={frame}
      compact={compact}
      webBase={sampleBases.web}
      state="ready"
      account={profileAccount}
      exportHref={profileExportHref()}
      timeZones={profileZones}
      onDismissZoneOffer={() => {}}
      onSaveField={() => {}}
      {...preview}
      deleteError={
        readFailed ? "Couldn’t check whether these are settled." : undefined
      }
      panel={panel}
      onPanelChange={(next) => {
        setPanel(next === "delete" ? next : null);
      }}
      onDelete={() => {}}
    />
  );
}

const returnToDeletion = (element: HTMLElement) => {
  const win = element.ownerDocument.defaultView;
  if (!win) return;
  win.dispatchEvent(new Event("blur"));
  win.dispatchEvent(new Event("focus"));
  element.ownerDocument.dispatchEvent(new Event("visibilitychange"));
};

async function expectDeletionQuestion(
  body: HTMLElement,
  name: string | RegExp,
) {
  const dialog = await within(body).findByRole("alertdialog", { name });
  await waitFor(() => expect(within(dialog).getByText(name)).toBeVisible());
}

export const DeletionOneBlocker: Story = {
  ...OnlyOwner,
  name: "Account deletion, one blocker",
  render: () => <DeletionReturnStory start={1} />,
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    await expectDeletionQuestion(
      body,
      /First, give .*Rowanfield.* a new owner/u,
    );
  },
};

export const DeletionSoloBlocker: Story = {
  ...OnlyOwner,
  name: "Account deletion, only organization member remains",
  render: () => <DeletionReturnStory start={2} keepSolo />,
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    const page = within(body);
    await expectDeletionQuestion(body, "First, settle these two");
    returnToDeletion(canvasElement);
    const studio = deletionRefusalSample.orgs[1];
    await expectDeletionQuestion(body, /First, delete .*Elena’s studio/u);
    const organization = page.getByRole("link", {
      name: "Delete organization",
    });
    await expect(organization).toHaveAttribute(
      "href",
      `${sampleBases.web}/${studio.slug}/settings`,
    );
    await expect(organization).toHaveAttribute("target", "_blank");
  },
};

export const DeletionBlockersSettled: Story = {
  ...OnlyOwner,
  name: "Account deletion, blockers settled",
  render: () => <DeletionReturnStory start={2} />,
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    const page = within(body);
    await expectDeletionQuestion(body, "First, settle these two");
    returnToDeletion(canvasElement);
    await expectDeletionQuestion(
      body,
      /First, give .*Rowanfield.* a new owner/u,
    );
    returnToDeletion(canvasElement);
    await expectDeletionQuestion(body, "Delete your account?");
    await expect(page.getByRole("textbox", { name: /^Type /u })).toHaveValue(
      "",
    );
  },
};

export const DeletionBlockersRefreshFailed: Story = {
  ...OnlyOwner,
  name: "Account deletion, blocker refresh failed",
  render: () => <DeletionReturnStory start={2} fail />,
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    const page = within(body);
    await expectDeletionQuestion(body, "First, settle these two");
    returnToDeletion(canvasElement);
    await expect(await page.findByRole("alert")).toHaveTextContent(
      "Couldn’t check whether these are settled.",
    );
    await expect(
      page.getByRole("link", { name: "Delete organization" }),
    ).toBeVisible();
  },
};

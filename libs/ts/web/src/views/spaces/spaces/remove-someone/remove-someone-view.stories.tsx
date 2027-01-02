import { usePhonePreference } from "@lorebay/ui/popover";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { expect, waitFor, within } from "storybook/test";
import { MembersStory } from "../../../../sample/members-story";
import { removalStoryFixture } from "../../../../sample/space-members";
import { RemoveSomeoneView } from "./remove-someone-view";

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

async function dialogQueries(canvasElement: HTMLElement) {
  const dialog = await within(canvasElement.ownerDocument.body).findByRole(
    "alertdialog",
  );
  return within(dialog);
}

const openChanges: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  const dialog = await dialogQueries(canvasElement);
  await userEvent.click(
    await dialog.findByRole("button", { name: "See what changes" }),
  );
  await expect(
    await dialog.findByRole("heading", { name: "Stops" }),
  ).toBeVisible();
};

function RemovalExample({
  state,
  changing,
  offers,
}: {
  state: "small" | "large" | "pending" | "error" | "refusal";
  /** Shows the sheet after the facts grew under it. */
  changing?: "remove" | "viewer" | "leave";
  /** Task offers that end unanswered, beside any agent's work. */
  offers?: number;
}) {
  const phone = usePhonePreference() === true;
  const fixture = removalStoryFixture(state === "large");
  const { person, data } = fixture;
  return (
    <RemoveSomeoneView
      {...fixture}
      phone={phone}
      change={{
        kind:
          changing ??
          (state === "pending" || state === "error" || state === "refusal"
            ? "leave"
            : "remove"),
        id: person.id,
      }}
      data={{
        ...data,
        changed: Boolean(changing),
        requestsWithdrawn: offers,
        refusal:
          state === "refusal" ? "Make someone else Owner first." : undefined,
      }}
      presence={{ open: true, onOpenChangeComplete: () => {} }}
      onClose={() => {}}
      onConfirm={() => {}}
      previewPending={state === "pending"}
      previewError={
        state === "error" ? "Couldn’t check where work goes." : undefined
      }
      onRetryPreview={() => {}}
      onRestorePreview={() => {}}
    />
  );
}

export const Closed: Story = {
  ...RemoveWork,
  name: "Closed",
};

export const Opened: Story = {
  ...RemoveWork,
  name: "Opened",
  play: openChanges,
};

export const Small: Story = {
  render: () => <RemovalExample state="small" />,
  play: openChanges,
};

async function expectInViewport(button: HTMLElement) {
  await waitFor(async () => {
    const { top, bottom } = button.getBoundingClientRect();
    await expect(top).toBeGreaterThanOrEqual(0);
    await expect(bottom).toBeLessThanOrEqual(
      button.ownerDocument.documentElement.clientHeight,
    );
  });
}

export const Large: Story = {
  tags: ["rtl"],
  render: () => <RemovalExample state="large" />,
  play: async (context) => {
    await openChanges(context);
    const dialog = await dialogQueries(context.canvasElement);
    await expect(dialog.getByRole("button", { name: "6 more" })).toBeVisible();
    await expectInViewport(dialog.getByRole("button", { name: "Cancel" }));
    await expectInViewport(dialog.getByRole("button", { name: /^Remove$/u }));
  },
};

export const LargePhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <RemovalExample state="large" />,
  play: async (context) => {
    const dialog = await dialogQueries(context.canvasElement);
    await expectInViewport(
      await dialog.findByRole("button", { name: "Cancel" }),
    );
    await expectInViewport(dialog.getByRole("button", { name: /^Remove$/u }));
    await openChanges(context);
    await expectInViewport(dialog.getByRole("button", { name: "Back" }));
  },
};

export const ViewerOpened: Story = {
  args: { state: "viewer" },
  play: openChanges,
};

export const LeaveOpened: Story = {
  args: { state: "leave" },
  play: openChanges,
};

export const LastOwner: Story = {
  render: () => <RemovalExample state="refusal" />,
};

export const PreviewPending: Story = {
  render: () => <RemovalExample state="pending" />,
};

export const PreviewError: Story = {
  render: () => <RemovalExample state="error" />,
};

function changedStory(
  changing: "remove" | "viewer" | "leave",
  action: string,
): Story {
  return {
    render: () => <RemovalExample state="small" changing={changing} />,
    play: async ({ canvasElement }) => {
      const dialog = await dialogQueries(canvasElement);
      const line = await dialog.findByText("This changed since you opened it.");
      // The sheet fades in, and a transparent line doesn't count as visible.
      await waitFor(() => expect(line).toBeVisible());
      await expectInViewport(dialog.getByRole("button", { name: action }));
    },
  };
}

function onPhone(story: Story): Story {
  return {
    ...story,
    globals: { viewport: { value: "phone", isRotated: false } },
  };
}

export const RemoveChanged: Story = changedStory("remove", "Remove");
export const RemoveChangedPhone = onPhone(RemoveChanged);
export const ViewerChanged: Story = changedStory("viewer", "Make Viewer");
export const ViewerChangedPhone = onPhone(ViewerChanged);
export const LeaveChanged: Story = changedStory("leave", "Leave");
export const LeaveChangedPhone = onPhone(LeaveChanged);

export const OfferWithdrawn: Story = {
  render: () => <RemovalExample state="small" changing="remove" offers={1} />,
  play: async ({ canvasElement }) => {
    const dialog = await dialogQueries(canvasElement);
    const offer = await dialog.findByText(/1 request( is withdrawn|$)/u);
    await waitFor(() => expect(offer).toBeVisible());
    await expectInViewport(dialog.getByRole("button", { name: "Remove" }));
  },
};
export const OfferWithdrawnPhone = onPhone(OfferWithdrawn);

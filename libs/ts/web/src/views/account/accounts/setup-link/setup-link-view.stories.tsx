import { world } from "@lorebay/ui/story-data";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn } from "storybook/test";

import { webMessages } from "../../../../../messages";
import { routePath } from "../../../../routes";
import { initialSpaces } from "../../../../sample/spaces";
import { sampleBases, waysInFixture } from "../../../../sample/ways-in";
import { SetupLinkView, type SetupLinkViewProps } from "./setup-link-view";

const { demo, worst } = waysInFixture;
const accept = fn<(spaces: FormDataEntryValue[]) => void>();
const controls = {
  action: (form: FormData) => {
    accept(form.getAll("spaces"));
  },
};
const confirmControls = { action: fn() };
const switchAccount = { action: fn() };
const signInHref = sampleBases.web + routePath("sign_in");
const orgHref =
  sampleBases.web + routePath("namespace", { namespace: world.org.slug });

const offer = {
  organization: demo.org,
  email: demo.email,
  role: "member",
  expires: "Dec 18, 2026, 4:30 PM",
} as const;
const crew = world.spaces.find(({ id }) => id === "crew");
const [handbook, training] = initialSpaces("no-memberships", false);
if (!crew || !handbook || !training)
  throw new Error("Missing Rowanfield spaces");
const withSpaces = {
  ...offer,
  spaces: [{ id: crew.id, name: crew.name, role: "contributor" }],
  openSpaces: [
    { id: handbook.id, name: handbook.name, role: "viewer" },
    { id: training.id, name: training.name, role: "contributor" },
  ],
} as const;

function Preview(args: SetupLinkViewProps) {
  const [picked, setPicked] = useState<readonly string[]>(
    args.state === "offer" ? (args.selected ?? []) : [],
  );
  if (args.state !== "offer") return <SetupLinkView {...args} />;
  return (
    <SetupLinkView
      {...args}
      selected={picked}
      onSelectionChange={(id, selected) => {
        setPicked((current) =>
          selected ? [...current, id] : current.filter((entry) => entry !== id),
        );
      }}
    />
  );
}

const meta = {
  title: "Account/Accounts/Setup link",
  component: Preview,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof Preview>;
export default meta;
type Story = StoryObj<typeof meta>;

const phone = { viewport: { value: "phone", isRotated: false } };

export const Offer: Story = {
  name: "Offer",
  args: { state: "offer", offer, controls },
};
export const OfferPhone: Story = {
  ...Offer,
  name: "Offer on a phone",
  globals: phone,
};
export const OfferWithSpaces: Story = {
  name: "Offer with spaces",
  args: { state: "offer", offer: withSpaces, controls },
  play: async ({ canvas, userEvent }) => {
    const choices = canvas.getByText("Open spaces 2");
    const handbookChoice = canvas.getByRole("checkbox", {
      name: /Company handbook/u,
    });
    await expect(handbookChoice).not.toBeVisible();
    await expect(canvas.getByText(crew.name)).toBeVisible();
    await userEvent.tab();
    await expect(choices).toHaveFocus();
    await userEvent.click(choices);
    const trainingChoice = canvas.getByRole("checkbox", {
      name: /Partner training/u,
    });
    await userEvent.tab();
    await expect(handbookChoice).toHaveFocus();
    await userEvent.keyboard(" ");
    await expect(handbookChoice).toBeChecked();
    await userEvent.click(trainingChoice);
    await userEvent.click(handbookChoice);
    await userEvent.click(canvas.getByRole("button", { name: "Accept" }));
    await expect(accept).toHaveBeenLastCalledWith([training.id]);
    await userEvent.click(trainingChoice);
    await userEvent.click(choices);
  },
};
export const OfferWithSpacesPhone: Story = {
  ...OfferWithSpaces,
  name: "Offer with spaces on a phone",
  globals: phone,
};
export const OfferAdmin: Story = {
  ...Offer,
  name: "Admin offer",
  args: {
    state: "offer",
    offer: {
      ...offer,
      role: "admin",
      spaces: [{ id: crew.id, name: crew.name, role: "admin" }],
    },
    controls,
  },
};
export const OfferChanged: Story = {
  name: "Offer changed",
  args: {
    state: "offer",
    offer: { ...withSpaces, openSpaces: withSpaces.openSpaces.slice(0, 1) },
    selected: [handbook.id],
    reviewOpenSpaces: true,
    controls,
    notice: {
      tone: "warning",
      message: webMessages("en").account.setupLink.openSpacesChanged,
    },
  },
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.getByRole("alert")).toBeVisible();
    await expect(canvas.getByRole("checkbox")).toBeChecked();
    await userEvent.click(canvas.getByRole("button", { name: "Accept" }));
    await expect(accept).toHaveBeenLastCalledWith([handbook.id]);
  },
};
export const OfferChangedPhone: Story = {
  ...OfferChanged,
  name: "Offer changed on a phone",
  globals: phone,
};
const alreadyIn = {
  state: "already_in",
  organization: demo.org,
  message: `${demo.name} is already in ${demo.org}.`,
  href: orgHref,
} satisfies SetupLinkViewProps;
export const AlreadyIn: Story = {
  name: "Already in",
  args: alreadyIn,
};
export const AlreadyInPhone: Story = {
  ...AlreadyIn,
  name: "Already in on a phone",
  globals: phone,
};
export const JoinedWithSkippedSpace: Story = {
  name: "Joined with a skipped space",
  args: {
    state: "joined",
    organization: demo.org,
    href: orgHref,
    skippedSpaces: [training.name],
  },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByText(training.name, { exact: false }),
    ).toBeVisible();
    await expect(canvas.getByRole("link", { name: /Open/u })).toHaveAttribute(
      "href",
      orgHref,
    );
  },
};
export const JoinedWithSkippedSpacePhone: Story = {
  ...JoinedWithSkippedSpace,
  name: "Joined with a skipped space on a phone",
  globals: phone,
};
export const AlreadyInWithSkippedSpace: Story = {
  ...AlreadyIn,
  name: "Already in with a skipped space",
  args: { ...alreadyIn, skippedSpaces: [training.name] },
  play: JoinedWithSkippedSpace.play,
};
export const AlreadyInWithSkippedSpacePhone: Story = {
  ...AlreadyInWithSkippedSpace,
  name: "Already in with a skipped space on a phone",
  globals: phone,
};
export const AnotherAddress: Story = {
  name: "Another address",
  args: {
    state: "another_address",
    email: demo.otherEmail,
    controls: confirmControls,
    switchAccount,
  },
};
export const AnotherAddressPhone: Story = {
  ...AnotherAddress,
  name: "Another address on a phone",
  globals: phone,
};
export const AnotherAddressNoEmail: Story = {
  name: "Another address without email delivery",
  args: { state: "another_address", email: demo.otherEmail, switchAccount },
};
export const ConfirmLinkSent: Story = {
  name: "Confirm link sent",
  args: { state: "confirm_sent", controls: confirmControls, switchAccount },
};
export const ConfirmLinkSentPhone: Story = {
  ...ConfirmLinkSent,
  name: "Confirm link sent on a phone",
  globals: phone,
};
export const ConfirmLinkResent: Story = {
  name: "Confirm link resent",
  args: {
    state: "confirm_sent",
    controls: confirmControls,
    switchAccount,
    status: "sent",
  },
};
export const ConfirmLinkRateLimited: Story = {
  name: "Confirm link rate limited",
  args: {
    state: "confirm_sent",
    controls: confirmControls,
    switchAccount,
    notice: {
      tone: "warning",
      message: "Too many tries. Try again at 4:30 PM UTC.",
    },
  },
};
const ended = {
  state: "ended",
  sentence: "This setup link was used or has expired. Ask for a new one.",
} satisfies SetupLinkViewProps;
export const Ended: Story = { name: "Ended", args: ended };
export const EndedPhone: Story = {
  ...Ended,
  name: "Ended on a phone",
  globals: phone,
};
export const EndedSignedOut: Story = {
  ...Ended,
  name: "Ended signed out",
  args: { ...ended, signInHref },
};
export const EndedSignedOutPhone: Story = {
  ...EndedSignedOut,
  name: "Ended signed out on a phone",
  globals: phone,
};
export const NotOffered: Story = {
  name: "Not offered",
  args: {
    state: "not_offered",
    sentence: `${demo.org}'s people come from its Users file, so Lorebay gives no setup links here.`,
    signInHref,
  },
};
export const NotOfferedPhone: Story = {
  ...NotOffered,
  name: "Not offered on a phone",
  globals: phone,
};
export const PersonalNamespace: Story = {
  name: "Personal namespace",
  args: {
    state: "personal_namespace",
    sentence: `${demo.name}'s org is only for ${demo.name}, so no one else can join it.`,
  },
};
export const PersonalNamespacePhone: Story = {
  ...PersonalNamespace,
  name: "Personal namespace on a phone",
  globals: phone,
};
export const Slow: Story = {
  name: "Slow",
  args: { state: "offer", offer, controls, busy: true },
};
export const Offline: Story = {
  name: "Offline",
  args: { state: "offer", offer, controls, offline: true },
};
export const Loading: Story = { name: "Loading", args: { state: "loading" } };
export const NoScriptSpaces: Story = {
  name: "Spaces without JavaScript",
  args: { state: "offer", offer: withSpaces, controls, native: true },
};
export const WorstCase: Story = {
  name: "Worst case",
  args: {
    state: "offer",
    offer: {
      ...withSpaces,
      organization: worst.org,
      email: worst.email,
      openSpaces: initialSpaces("default", true)
        .filter(({ visibility }) => visibility === "Open")
        .slice(0, 8)
        .map(({ id, name }, index) => ({
          id,
          name,
          role: index % 2 === 0 ? "viewer" : "contributor",
        })),
    },
    controls,
  },
};
export const WorstCasePhone: Story = {
  ...WorstCase,
  name: "Worst case on a phone",
  globals: phone,
};

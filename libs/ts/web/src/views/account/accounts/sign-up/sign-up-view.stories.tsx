import { expect, waitFor, within } from "storybook/test";
import { routePath } from "../../../../routes";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { SlotPlaceholder } from "@lorebay/ui/slot-placeholder";
import { action } from "storybook/actions";
import {
  accountProviders,
  longAccountEmail,
  sixProviders,
} from "../../../../sample/account";
import { passwordRule } from "./account-validation";
import {
  signUpChallengeDraft,
  waysInPassword,
  type WaysInState,
} from "../../../../sample/ways-in";
import { renderWaysInHandoff } from "../../../../sample/ways-in-handoff";
import { WaysInStory } from "../../../../sample/ways-in-story";
import type { AuthChallenge } from "./account-parts";
import { SignUpView, type SignUpViewProps } from "./sign-up-view";
import {
  ConfirmEmailLinkView,
  EmailChangeConfirmedView,
  ExpiredEmailLinkView,
  SignInConfirmationSentView,
  SignUpEmailSentView,
  SignUpUnfinishedView,
} from "./email-link-view";

const meta = {
  title: "Account/Accounts/Sign up/Sign up",
  component: WaysInStory,
  parameters: { layout: "fullscreen" },
  args: { state: "sign-up:default", renderHandoff: renderWaysInHandoff },
} satisfies Meta<typeof WaysInStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  state: Extract<WaysInState, `sign-up:${string}`>,
  phone = false,
): Story {
  return {
    args: { state },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}

export const Default: Story = {
  ...story("sign-up:default"),
  args: {
    state: "sign-up:default",
    signUpNotice: <SlotPlaceholder name="signUpNotice" layout="block" />,
    newAccountNotice: (
      <SlotPlaceholder name="newAccountNotice" layout="block" />
    ),
  },
  name: "Sign up",
};
export const DefaultPhone: Story = {
  ...story("sign-up:default", true),
  args: Default.args,
  name: "Sign up on a phone",
};

export const Filled: Story = { ...story("sign-up:filled"), name: "Filled in" };
export const FilledPhone: Story = {
  ...story("sign-up:filled", true),
  name: "Filled in on a phone",
};

export const SetupLink: Story = {
  ...story("sign-up:setup"),
  name: "Sign up from a setup link",
};
export const SetupLinkPhone: Story = {
  ...story("sign-up:setup", true),
  name: "Sign up from a setup link on a phone",
};

export const Errors: Story = {
  ...story("sign-up:errors"),
  name: "Errors at the fields",
};
export const ErrorsPhone: Story = {
  ...story("sign-up:errors", true),
  name: "Errors at the fields on a phone",
};

export const Provider: Story = {
  ...story("sign-up:provider"),
  name: "Unverified provider address",
};
export const ProviderPhone: Story = {
  ...story("sign-up:provider", true),
  name: "Unverified provider address on a phone",
};

export const Allowlist: Story = {
  ...story("sign-up:allowlist"),
  name: "Not on the list",
};
export const AllowlistPhone: Story = {
  ...story("sign-up:allowlist", true),
  name: "Not on the list on a phone",
};

export const CheckEmail: Story = {
  ...story("sign-up:check-email"),
  name: "Check your email",
};
export const CheckEmailPhone: Story = {
  ...story("sign-up:check-email", true),
  name: "Check your email on a phone",
};

export const Already: Story = {
  ...story("sign-up:already"),
  name: "Has an account already (reads the same)",
};
export const AlreadyPhone: Story = {
  ...story("sign-up:already", true),
  name: "Has an account already (reads the same) on a phone",
};

export const Change: Story = {
  ...story("sign-up:change"),
  name: "Change the email address",
};
export const ChangePhone: Story = {
  ...story("sign-up:change", true),
  name: "Change the email address on a phone",
};

export const Confirm: Story = {
  ...story("sign-up:confirm"),
  name: "Confirm the link",
};
export const ConfirmPhone: Story = {
  ...story("sign-up:confirm", true),
  name: "Confirm the link on a phone",
};

export const Expired: Story = {
  ...story("sign-up:expired"),
  name: "Expired link",
};
export const ExpiredPhone: Story = {
  ...story("sign-up:expired", true),
  name: "Expired link on a phone",
};

export const EmailChange: Story = {
  ...story("sign-up:email-change"),
  name: "Confirm an email change",
};
export const EmailChangePhone: Story = {
  ...story("sign-up:email-change", true),
  name: "Confirm an email change on a phone",
};

export const EmailChangedOne = {
  ...story("sign-up:email-changed-one"),
  name: "Confirm the other address",
};
export const EmailChangedOnePhone: Story = {
  ...story("sign-up:email-changed-one", true),
  name: "Confirmed at one address on a phone",
};

export const EmailChanged: Story = {
  ...story("sign-up:email-changed"),
  name: "Confirmed at both addresses",
};
export const EmailChangedPhone: Story = {
  ...story("sign-up:email-changed", true),
  name: "Confirmed at both addresses on a phone",
};

export const Slow: Story = { ...story("sign-up:slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("sign-up:slow", true),
  name: "Slow on a phone",
};

export const Offline: Story = { ...story("sign-up:offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("sign-up:offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = { ...story("sign-up:loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("sign-up:loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = {
  ...story("sign-up:worst-case"),
  name: "WorstCase",
};
export const WorstCasePhone: Story = {
  ...story("sign-up:worst-case", true),
  name: "WorstCase on a phone",
};

function SignUpStateStory(props: Partial<SignUpViewProps>) {
  return (
    <SignUpView
      signUp="open"
      passwordRule={passwordRule}
      providers={Object.values(accountProviders)}
      methods={{ password: true, emailLink: false, passkey: false }}
      onSignIn={action("Sign in")}
      onSubmit={action("Create account")}
      onProvider={action("Continue with provider")}
      {...props}
    />
  );
}

export const Closed: Story = {
  name: "Closed sign-up",
  render: () => <SignUpStateStory signUp="closed" />,
};
export const ClosedPhone: Story = {
  ...Closed,
  name: "Closed sign-up on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupLinkLongAddress: Story = {
  name: "Setup link for a long address",
  render: () => (
    <SignUpStateStory
      providers={[]}
      setupLink={{
        addressFor:
          "maximiliana.featherstonehaugh@regional-research.rowanfield.example.com",
      }}
    />
  ),
};
export const SetupLinkLongAddressPhone: Story = {
  ...SetupLinkLongAddress,
  name: "Setup link for a long address on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SetupLinkNamesAddress: Story = {
  name: "Setup link that keeps its address private",
  render: () => <SignUpStateStory setupLink={{ namesAddress: true }} />,
};

export const SixProviders: Story = {
  name: "Six providers",
  render: () => <SignUpStateStory providers={sixProviders} />,
};
export const SixProvidersPhone: Story = {
  ...SixProviders,
  name: "Six providers on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProvidersOnly: Story = {
  name: "Providers without email sign-up",
  render: () => (
    <SignUpStateStory
      methods={{ password: false, emailLink: false, passkey: false }}
    />
  ),
};
export const ProvidersOnlyPhone: Story = {
  ...ProvidersOnly,
  name: "Providers without email sign-up on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ProvidersOnlyCheck: Story = {
  name: "Providers without email sign-up and a failed security check",
  render: () => (
    <SignUpStateStory
      methods={{ password: false, emailLink: false, passkey: false }}
      challenge={{ state: "failed", onRetry: action("Retry security check") }}
      challengeField={<SlotPlaceholder name="botCheck" layout="block" />}
    />
  ),
};
export const ProvidersOnlyCheckPhone: Story = {
  ...ProvidersOnlyCheck,
  name: "Providers without email sign-up and a failed security check on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

const unsavedSentence =
  "We couldn’t finish setting up your account. Your password may not be saved.";

export const Hosted: Story = {
  name: "Sign up by email address alone",
  render: () => <SignUpStateStory emailOnly />,
};
export const HostedPhone: Story = {
  ...Hosted,
  name: "Sign up by email address alone on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckEmailOtherWays: Story = {
  name: "Check your email with other ways in",
  render: () => (
    <SignUpEmailSentView
      email={longAccountEmail}
      onChangeEmail={action("Change it")}
      providers={["Google", "GitHub"]}
      resend={{ onResend: action("Send it again") }}
    />
  ),
};
export const CheckEmailOtherWaysPhone: Story = {
  ...CheckEmailOtherWays,
  name: "Check your email with other ways in on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SendAgainRefused: Story = {
  name: "Send it again refused",
  render: () => (
    <SignUpEmailSentView
      email={longAccountEmail}
      onChangeEmail={action("Change it")}
      providers={["Google", "GitHub"]}
      resend={{ onResend: action("Send it again"), failed: true }}
      notice={{ message: "Try again in 40 minutes." }}
    />
  ),
};
export const SendAgainRefusedPhone: Story = {
  ...SendAgainRefused,
  name: "Send it again refused on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ConfirmAccount: Story = {
  name: "Confirm with a name and password",
  render: () => (
    <ConfirmEmailLinkView
      kind="sign_up"
      newAccount={{
        email: longAccountEmail,
        rule: passwordRule,
        notice: <SlotPlaceholder name="newAccountNotice" layout="block" />,
      }}
      onConfirm={action("Confirm")}
    />
  ),
};
export const ConfirmAccountPhone: Story = {
  ...ConfirmAccount,
  name: "Confirm with a name and password on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ConfirmAccountRefused: Story = {
  name: "Name and password refused",
  render: () => (
    <ConfirmEmailLinkView
      kind="sign_up"
      newAccount={{
        email: longAccountEmail,
        rule: passwordRule,
        ruleHidden: true,
        errors: {
          name: "Enter your name.",
          password: passwordRule,
        },
      }}
      onConfirm={action("Confirm")}
    />
  ),
};
export const ConfirmAccountRefusedPhone: Story = {
  ...ConfirmAccountRefused,
  name: "Name and password refused on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeadSignUpLink: Story = {
  name: "Dead sign-up link",
  render: () => <ExpiredEmailLinkView newerEmail href="/sign-up" />,
};
export const DeadSignUpLinkPhone: Story = {
  ...DeadSignUpLink,
  name: "Dead sign-up link on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeadSignUpLinkInvited: Story = {
  name: "Dead sign-up link on an invite-only server",
  render: () => (
    <ExpiredEmailLinkView newerEmail signInHref="/sign-in" setupLink />
  ),
};
export const DeadSignUpLinkInvitedPhone: Story = {
  ...DeadSignUpLinkInvited,
  name: "Dead sign-up link on an invite-only server on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const DeadSignUpLinkSignedIn: Story = {
  name: "Dead sign-up link while signed in",
  render: () => <ExpiredEmailLinkView newerEmail continueHref="/" />,
};
export const DeadSignUpLinkSignedInPhone: Story = {
  ...DeadSignUpLinkSignedIn,
  name: "Dead sign-up link while signed in on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PasswordUnsaved: Story = {
  name: "Sign-up did not finish",
  render: () => (
    <SignUpUnfinishedView
      sentence={unsavedSentence}
      passwordUnsaved
      forgotPasswordHref="/forgot-password"
    />
  ),
};
export const PasswordUnsavedPhone: Story = {
  ...PasswordUnsaved,
  name: "Sign-up did not finish on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const PasswordUnsavedNoRecovery: Story = {
  name: "Sign-up did not finish without recovery",
  render: () => (
    <SignUpUnfinishedView
      sentence={unsavedSentence}
      passwordUnsaved
      signInHref="/sign-in"
    />
  ),
};
export const PasswordUnsavedNoRecoveryPhone: Story = {
  ...PasswordUnsavedNoRecovery,
  name: "Sign-up did not finish without recovery on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SignUpRefused: Story = {
  name: "Sign-up refused at the link",
  render: () => (
    <SignUpUnfinishedView
      sentence="Sign-up on this server is open only to people its admins let in."
      signInHref="/sign-in"
    />
  ),
};
export const SignUpRefusedPhone: Story = {
  ...SignUpRefused,
  name: "Sign-up refused at the link on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChooseUsername: Story = {
  name: "Choose a username while signing up",
  render: () => <SignUpStateStory usernameChoice={{}} />,
};

export const UsernameTaken: Story = {
  name: "Username taken while signing up",
  render: () => (
    <SignUpStateStory
      initialDraft={{
        name: "Maya Chen",
        email: "maya@example.com",
        username: "maya",
      }}
      errors={{
        username:
          "lorebay.example.com/maya is taken. Try lorebay.example.com/maya-2.",
      }}
      usernameChoice={{ suggestion: "maya-2" }}
    />
  ),
};
export const UsernameTakenPhone: Story = {
  ...UsernameTaken,
  name: "Username taken while signing up on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const UsernameFromNameScripts: Story = {
  name: "Username suggested from any script while signing up",
  render: () => <SignUpStateStory usernameChoice={{}} />,
  play: async ({ canvas, userEvent }) => {
    const nameInput = canvas.getByRole("textbox", { name: "Name" });
    const usernameInput = canvas.getByRole("textbox", { name: "Username" });
    await userEvent.type(nameInput, "Großbäckerei");
    await expect(usernameInput).toHaveValue("grossbackerei");
    await userEvent.clear(nameInput);
    await userEvent.type(nameInput, "東京チーム");
    await expect(usernameInput).toHaveValue("person");
    await expect(usernameInput).toBeEnabled();
  },
};

export const TimeZoneRefused: Story = {
  name: "Time zone the server can’t use",
  render: () => (
    <SignUpStateStory
      initialDraft={{
        name: "Maya Chen",
        email: "maya@example.com",
        username: "maya-chen",
        timeZone: "Etc/Unknown",
      }}
      errors={{ timeZone: "Enter a time zone like Europe/Berlin or UTC." }}
      usernameChoice={{}}
    />
  ),
};

function SignUpChallengeStory({ state }: { state: AuthChallenge["state"] }) {
  return (
    <SignUpView
      signUp="open"
      passwordRule={passwordRule}
      providers={Object.values(accountProviders)}
      methods={{ password: true, emailLink: true, passkey: false }}
      initialDraft={signUpChallengeDraft()}
      challenge={{
        state,
        onRetry: action("Retry security check"),
      }}
      onSignIn={() => {}}
      onSubmit={() => {}}
      onProvider={() => {}}
      onEmailLink={() => {}}
    />
  );
}

export const ChallengeFailed: Story = {
  name: "Security check failed",
  render: () => <SignUpChallengeStory state="failed" />,
};

export const ChallengeChecking: Story = {
  name: "Checking",
  render: () => <SignUpChallengeStory state="checking" />,
};

export const ChallengeRecovered: Story = {
  name: "Security check ready",
  render: () => <SignUpChallengeStory state="ready" />,
};

function ResendChallengeStory({ state }: { state: AuthChallenge["state"] }) {
  return (
    <SignInConfirmationSentView
      email={signUpChallengeDraft().email}
      challenge={{ state, onRetry: action("Retry security check") }}
      resend={{ onResend: action("Send it again") }}
    />
  );
}

export const ResendChallengeFailed: Story = {
  name: "Security check failed before sending again",
  render: () => <ResendChallengeStory state="failed" />,
};

export const ResendChallengeChecking: Story = {
  name: "Checking before sending again",
  render: () => <ResendChallengeStory state="checking" />,
};

export const BothAddressesConfirmed: Story = {
  name: "Email change confirmed · Profile",
  render: () => (
    <EmailChangeConfirmedView
      confirmBoth
      continueHref={routePath("settings_profile")}
      signedIn
    />
  ),
};

export const EmailChangeConfirmed: Story = {
  name: "Email change confirmed · Saved",
  render: () => (
    <EmailChangeConfirmedView
      continueHref={routePath("settings_profile")}
      signedIn
    />
  ),
};

export const EmailChangeConfirmedPhone: Story = {
  name: "Email change confirmed · Saved on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <EmailChangeConfirmedView
      continueHref={routePath("settings_profile")}
      signedIn
    />
  ),
};

export const EmailChangeConfirmedSignedOut: Story = {
  name: "Email change confirmed · Sign in",
  render: () => (
    <EmailChangeConfirmedView
      continueHref={
        routePath("sign_in") +
        "?next=" +
        encodeURIComponent(routePath("settings_profile"))
      }
    />
  ),
};

export const ExpiredEmailChange: Story = {
  name: "Expired email-change link",
  render: () => (
    <ExpiredEmailLinkView continueHref={routePath("settings_profile")} />
  ),
};

export const ExpiredEmailChangePhone: Story = {
  name: "Expired email-change link on a phone",
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <ExpiredEmailLinkView continueHref={routePath("settings_profile")} />
  ),
};

export const FirstSpaceForANewAccount: Story = {
  ...Default,
  name: "Create the first space for a new account",
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const namespace = "mira-lane";
    const space = "studio-notes";
    const address = routePath("space", { namespace, space });
    await userEvent.type(canvas.getByLabelText("Name"), "Mira Lane");
    await userEvent.type(
      canvas.getByLabelText("Email"),
      "mira-lane@example.com",
    );
    await userEvent.type(canvas.getByLabelText("Password"), waysInPassword);
    await userEvent.click(
      canvas.getByRole("button", { name: "Create account" }),
    );
    await expect(
      await canvas.findByText("mira-lane@example.com"),
    ).toBeVisible();
    await userEvent.click(canvas.getByText("Preview controls"));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Open the link in the email" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Confirm" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "You’re in no spaces yet" }),
    ).toBeVisible();
    await userEvent.click(
      await canvas.findByRole("button", { name: "Create a space" }),
    );
    const creation = within(
      await page.findByRole("dialog", { name: "Create a space" }),
    );
    await userEvent.type(
      creation.getByRole("textbox", { name: "Name" }),
      "Studio notes",
    );
    await expect(creation.getByText(/mira-lane\/studio-notes/u)).toBeVisible();
    await userEvent.click(
      creation.getByRole("button", { name: "Create space" }),
    );
    const link = (
      await canvas.findAllByRole("link", { name: /Studio notes/u })
    ).find((candidate) => candidate.getAttribute("href") === address);
    if (!link) throw new Error("Missing the new personal space address.");
    await userEvent.click(link);
    const settings = await canvas.findByRole("link", { name: "Settings" });
    await expect(settings).toHaveAttribute(
      "href",
      routePath("space_settings", { namespace, space }),
    );
    await userEvent.click(settings);
    await waitFor(async () => {
      await expect(canvas.getByTitle("Mira Lane's org")).toBeVisible();
      await expect(
        canvas.queryByText("Rowanfield", { exact: true }),
      ).toBeNull();
    });
    await expect(canvas.getByRole("link", { name: "Home" })).toHaveAttribute(
      "href",
      routePath("home") + "?namespace=mira-lane",
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Open End this space" }),
    );
    const archive = await canvas.findByRole("button", { name: "Archive…" });
    await expect(archive).toBeEnabled();
    await userEvent.click(archive);
    const confirmation = await page.findByRole("alertdialog", {
      name: "Archive Studio notes?",
    });
    await waitFor(async () => {
      await expect(confirmation).toBeVisible();
    });
    await expect(
      within(confirmation).getByRole("button", { name: "Archive the space" }),
    ).toBeEnabled();
    await userEvent.click(
      within(confirmation).getByRole("button", { name: "Keep the space" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Settings" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Open Advanced" }),
    );
    const settingsMain = within(canvas.getByRole("main"));
    await expect(
      await settingsMain.findByRole("link", { name: "Knowledge" }),
    ).toHaveAttribute(
      "href",
      routePath("knowledge", { namespace, space }) + "?view=rules",
    );
  },
};

export const OpenSetupLinkAfterSignup: Story = {
  ...SetupLink,
  name: "Open the setup link after sign-up",
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      canvas.getByRole("button", { name: "Create account" }),
    );
    await userEvent.click(await canvas.findByText("Preview controls"));
    await userEvent.click(
      await canvas.findByRole("button", { name: "Open the link in the email" }),
    );
    await userEvent.click(
      await canvas.findByRole("button", { name: "Confirm" }),
    );
    await expect(
      await canvas.findByRole("heading", { name: "Join Rowanfield?" }),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Accept" })).toBeVisible();
    await expect(canvas.queryByText(/setup-7k2/u)).toBeNull();
    await expect(new URL(window.location.href).searchParams.has("code")).toBe(
      false,
    );
  },
};

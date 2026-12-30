import { Link as UiLink } from "@lorebay/ui/link";
import { world } from "@lorebay/ui/story-data";
import { expect } from "storybook/test";
import { routePath } from "../../../../routes";
import {
  SpaceStorySession,
  useSpaceStorySession,
} from "../../../../sample/story-session";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { action } from "storybook/actions";
import { accountProviders, sixProviders } from "../../../../sample/account";
import {
  signInChallengeDraft,
  waysInPassword,
  type WaysInState,
} from "../../../../sample/ways-in";
import { renderWaysInHandoff } from "../../../../sample/ways-in-handoff";
import { StoryLanguageProvider } from "../../../../sample/account-story";
import { WaysInStory } from "../../../../sample/ways-in-story";
import type { AuthChallenge } from "../sign-up/account-parts";
import {
  DownloadStartedView,
  SignInView,
  type SignInViewProps,
} from "./sign-in-view";

const meta = {
  title: "Account/Accounts/Sign in/Sign in",
  component: WaysInStory,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story) => (
      <StoryLanguageProvider>
        <Story />
      </StoryLanguageProvider>
    ),
  ],
  args: { state: "sign-in:default", renderHandoff: renderWaysInHandoff },
} satisfies Meta<typeof WaysInStory>;
export default meta;
type Story = StoryObj<typeof meta>;

function story(
  state: Extract<WaysInState, `sign-in:${string}`>,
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
  args: {
    newAccountNotice: (
      <p>
        By creating an account, you accept the{" "}
        <UiLink href="#terms">Terms</UiLink> and{" "}
        <UiLink href="#privacy">Privacy Policy</UiLink>.
      </p>
    ),
  },
  name: "Sign in",
};
export const DefaultPhone: Story = {
  ...story("sign-in:default", true),
  args: Default.args,
  name: "Sign in on a phone",
};

export const Errors: Story = {
  ...story("sign-in:errors"),
  name: "Errors at the fields",
};
export const ErrorsPhone: Story = {
  ...story("sign-in:errors", true),
  name: "Errors at the fields on a phone",
};

export const Wrong: Story = {
  ...story("sign-in:wrong"),
  name: "Wrong password",
};
export const WrongPhone: Story = {
  ...story("sign-in:wrong", true),
  name: "Wrong password on a phone",
};

export const Ended: Story = {
  ...story("sign-in:ended"),
  name: "Sign-in ended",
};
export const EndedPhone: Story = {
  ...story("sign-in:ended", true),
  name: "Sign-in ended on a phone",
};

export const UsesGoogle: Story = {
  ...story("sign-in:uses-google"),
  name: "Uses Google (reads the same)",
};
export const UsesGooglePhone: Story = {
  ...story("sign-in:uses-google", true),
  name: "Uses Google (reads the same) on a phone",
};

export const Unconfirmed: Story = {
  ...story("sign-in:unconfirmed"),
  name: "Unconfirmed address",
};
export const UnconfirmedPhone: Story = {
  ...story("sign-in:unconfirmed", true),
  name: "Unconfirmed address on a phone",
};

export const UnconfirmedSent: Story = {
  ...story("sign-in:unconfirmed-sent"),
  name: "Sign-in confirmation sent",
};
export const UnconfirmedSentPhone: Story = {
  ...story("sign-in:unconfirmed-sent", true),
  name: "Sign-in confirmation sent on a phone",
};

export const Rate: Story = { ...story("sign-in:rate"), name: "Too many tries" };
export const RatePhone: Story = {
  ...story("sign-in:rate", true),
  name: "Too many tries on a phone",
};

export const Provider: Story = {
  ...story("sign-in:provider"),
  name: "GitHub shares no address",
};
export const ProviderPhone: Story = {
  ...story("sign-in:provider", true),
  name: "GitHub shares no address on a phone",
};

export const Allowlist: Story = {
  ...story("sign-in:allowlist"),
  name: "Not on the list",
};
export const AllowlistPhone: Story = {
  ...story("sign-in:allowlist", true),
  name: "Not on the list on a phone",
};

export const Unfinished: Story = {
  ...story("sign-in:unfinished"),
  name: "Sign-in didn't finish",
};
export const UnfinishedPhone: Story = {
  ...story("sign-in:unfinished", true),
  name: "Sign-in didn't finish on a phone",
};

export const Link: Story = { ...story("sign-in:link"), name: "From a link" };
export const LinkPhone: Story = {
  ...story("sign-in:link", true),
  name: "From a link on a phone",
};

export const Fresh = { ...story("sign-in:fresh"), name: "Fresh sign-in" };
export const FreshPhone: Story = {
  ...story("sign-in:fresh", true),
  name: "Sign in again, for what on a phone",
};

export const FreshWrong: Story = {
  ...story("sign-in:fresh-wrong"),
  name: "Sign in again · wrong password",
};
export const FreshWrongPhone: Story = {
  ...story("sign-in:fresh-wrong", true),
  name: "Sign in again · wrong password on a phone",
};

export const FreshOffline: Story = {
  ...story("sign-in:fresh-offline"),
  name: "Sign in again · offline",
};
export const FreshOfflinePhone: Story = {
  ...story("sign-in:fresh-offline", true),
  name: "Sign in again · offline on a phone",
};

export const FreshSlow: Story = {
  ...story("sign-in:fresh-slow"),
  name: "Sign in again · slow",
};
export const FreshSlowPhone: Story = {
  ...story("sign-in:fresh-slow", true),
  name: "Sign in again · slow on a phone",
};

export const FreshLoading: Story = {
  ...story("sign-in:fresh-loading"),
  name: "Sign in again · loading",
};
export const FreshLoadingPhone: Story = {
  ...story("sign-in:fresh-loading", true),
  name: "Sign in again · loading on a phone",
};

export const Slow: Story = { ...story("sign-in:slow"), name: "Slow" };
export const SlowPhone: Story = {
  ...story("sign-in:slow", true),
  name: "Slow on a phone",
};

export const Offline: Story = { ...story("sign-in:offline"), name: "Offline" };
export const OfflinePhone: Story = {
  ...story("sign-in:offline", true),
  name: "Offline on a phone",
};

export const Loading: Story = { ...story("sign-in:loading"), name: "Loading" };
export const LoadingPhone: Story = {
  ...story("sign-in:loading", true),
  name: "Loading on a phone",
};

export const WorstCase: Story = {
  ...story("sign-in:worst-case"),
  name: "WorstCase",
};
export const WorstCasePhone: Story = {
  ...story("sign-in:worst-case", true),
  name: "WorstCase on a phone",
};

function SignInMethodsStory({
  recovery,
  ...props
}: Pick<
  SignInViewProps,
  | "providers"
  | "methods"
  | "emailOnly"
  | "forExport"
  | "fresh"
  | "step"
  | "backHref"
  | "ended"
  | "entry"
  | "refusal"
  | "newAccountNotice"
> & {
  recovery?: boolean;
}) {
  return (
    <SignInView
      {...props}
      onSignUp={action("Sign up")}
      onForgotPassword={
        props.methods.password || recovery
          ? action("Forgot your password?")
          : undefined
      }
      onEmailLink={action("Email me a sign-in link")}
      onPasskey={action("Sign in with a passkey")}
      onSubmit={action("Sign in")}
      onProvider={action("Continue with provider")}
    />
  );
}

const passwordOnly = { password: true, emailLink: false, passkey: false };
const phone = { value: "phone", isRotated: false };

export const PasswordOnly: Story = {
  name: "Password only",
  render: () => <SignInMethodsStory providers={[]} methods={passwordOnly} />,
};

export const ForExport: Story = {
  name: "Sign in again to export",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
      fresh
      step="export"
      backHref={routePath("namespace", { namespace: world.org.slug })}
    />
  ),
};
export const ForExportPhone: Story = {
  ...ForExport,
  name: "Sign in again to export on a phone",
  globals: { viewport: phone },
};

export const FreshAction: Story = {
  name: "Sign in again to do this",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
      fresh
      backHref={routePath("namespace", { namespace: world.org.slug })}
      entry={{
        returnTo: routePath("namespace", { namespace: world.org.slug }),
      }}
    />
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", { name: "Sign in again to do this." }),
    ).toBeVisible();
  },
};
export const FreshActionPhone: Story = {
  ...FreshAction,
  name: "Sign in again to do this on a phone",
  globals: { viewport: phone },
};

export const DeleteAccount: Story = {
  name: "Sign in again to delete your account",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
      fresh
      step="delete-account"
      backHref={routePath("settings_profile")}
    />
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", {
        name: "Sign in again to delete your account",
      }),
    ).toBeVisible();
    await expect(canvas.getByRole("link", { name: "Go back" })).toBeVisible();
  },
};
export const DeleteAccountPhone: Story = {
  ...DeleteAccount,
  name: "Sign in again to delete your account on a phone",
  globals: { viewport: phone },
};

export const EndedLink: Story = {
  name: "Sign-in ended from a link",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
      ended
      refusal={{ kind: "ended" }}
      entry={{
        returnTo: routePath("namespace", { namespace: world.org.slug }),
      }}
    />
  ),
  play: async ({ canvas }) => {
    await expect(
      canvas.getByRole("heading", { name: "Sign in to Lorebay" }),
    ).toBeVisible();
    await expect(
      canvas.queryByRole("heading", { name: "Sign in to open this link" }),
    ).toBeNull();
    await expect(
      canvas.getByText("This browser's sign-in ended. Sign in again."),
    ).toBeVisible();
  },
};
export const EndedLinkPhone: Story = {
  ...EndedLink,
  name: "Sign-in ended from a link on a phone",
  globals: { viewport: phone },
};

export const ForDownload: Story = {
  name: "Sign in to download an export",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
      forExport="download"
    />
  ),
};
export const ForDownloadPhone: Story = {
  ...ForDownload,
  name: "Sign in to download an export on a phone",
  globals: { viewport: phone },
};

export const DownloadStarted: Story = {
  name: "Export download started",
  render: () => (
    <DownloadStartedView downloadHref="#download" continueHref="#app" />
  ),
};
export const DownloadStartedPhone: Story = {
  ...DownloadStarted,
  name: "Export download started on a phone",
  globals: { viewport: phone },
};

export const EmailAlone: Story = {
  name: "Email and password alone",
  render: () => (
    <SignInMethodsStory providers={[]} methods={passwordOnly} emailOnly />
  ),
};
export const EmailAlonePhone: Story = {
  ...EmailAlone,
  name: "Email and password alone on a phone",
  globals: { viewport: phone },
};

export const EmailLinkOnly: Story = {
  name: "Email link only",
  render: () => (
    <SignInMethodsStory
      providers={[]}
      methods={{ password: false, emailLink: true, passkey: false }}
      recovery
    />
  ),
};

export const OneProviderOnly: Story = {
  name: "One provider only",
  render: () => (
    <SignInMethodsStory
      providers={sixProviders.slice(2, 3)}
      methods={{ password: false, emailLink: false, passkey: false }}
    />
  ),
};
export const OneProviderOnlyPhone: Story = {
  ...OneProviderOnly,
  name: "One provider only on a phone",
  globals: { viewport: phone },
};

export const OneProvider: Story = {
  name: "A password and one provider",
  render: () => (
    <SignInMethodsStory
      providers={[accountProviders.google]}
      methods={passwordOnly}
    />
  ),
};
export const OneProviderPhone: Story = {
  ...OneProvider,
  name: "A password and one provider on a phone",
  globals: { viewport: phone },
};

export const EveryMethod: Story = {
  name: "Every method",
  render: () => (
    <SignInMethodsStory
      providers={Object.values(accountProviders)}
      methods={{ password: true, emailLink: true, passkey: true }}
    />
  ),
};
export const EveryMethodPhone: Story = {
  ...EveryMethod,
  name: "Every method on a phone",
  globals: { viewport: phone },
};

export const SixProviders: Story = {
  name: "Six providers",
  render: () => (
    <SignInMethodsStory providers={sixProviders} methods={passwordOnly} />
  ),
};
export const SixProvidersPhone: Story = {
  ...SixProviders,
  name: "Six providers on a phone",
  globals: { viewport: phone },
};

function SignInChallengeStory({ state }: { state: AuthChallenge["state"] }) {
  return (
    <SignInView
      providers={Object.values(accountProviders)}
      methods={{ password: true, emailLink: false, passkey: false }}
      initialDraft={signInChallengeDraft()}
      challenge={{
        state,
        onRetry: action("Retry security check"),
      }}
      onSignUp={() => {}}
      onForgotPassword={() => {}}
      onResendConfirmation={() => {}}
      onSubmit={() => {}}
      onProvider={() => {}}
    />
  );
}

export const ChallengeFailed: Story = {
  name: "Security check failed",
  render: () => <SignInChallengeStory state="failed" />,
};

export const ChallengeChecking: Story = {
  name: "Checking",
  render: () => <SignInChallengeStory state="checking" />,
};

export const ChallengeRecovered: Story = {
  name: "Security check ready",
  render: () => <SignInChallengeStory state="ready" />,
};

function FreshAdminGrant() {
  const session = useSpaceStorySession();
  const id = world.org.slug;
  const target = "priya";
  const revision = session.account.roleRevision(id, target);
  return (
    <SpaceStorySession.Provider value={session}>
      <output aria-label="Priya’s role revision">
        {id} · Jordan Ellis · Priya Nair · {revision}
      </output>
      <WaysInStory state="sign-in:fresh" />
    </SpaceStorySession.Provider>
  );
}

export const FreshAdminGrantAccepted: Story = {
  name: "Make Priya an admin after fresh sign-in",
  render: () => <FreshAdminGrant />,
  play: async ({ canvas, userEvent }) => {
    const revision = canvas.getByLabelText("Priya’s role revision");
    await expect(revision).toHaveTextContent(
      `${world.org.slug} · Jordan Ellis · Priya Nair · 1`,
    );
    await expect(
      canvas.getByText("Jordan Ellis", { exact: true }),
    ).toBeVisible();
    await expect(canvas.queryByText("Priya Nair is now an admin.")).toBeNull();
    await userEvent.type(canvas.getByLabelText("Password"), waysInPassword);
    await userEvent.click(canvas.getByRole("button", { name: "Sign in" }));
    await expect(
      await canvas.findByText("Priya Nair is now an admin."),
    ).toBeVisible();
    await expect(revision).toHaveTextContent(
      `${world.org.slug} · Jordan Ellis · Priya Nair · 2`,
    );
    await userEvent.click(
      canvas.getByRole("link", { name: "Back to Members" }),
    );
    const priya = await canvas.findByRole("link", {
      name: /Priya Nair.*Admin/u,
    });
    await expect(priya).toHaveAttribute(
      "href",
      `${routePath("member", { namespace: world.org.slug, username: "priya" })}?person=priya`,
    );
    await userEvent.click(priya);
    await expect(
      await canvas.findByRole("heading", { name: "Priya Nair" }),
    ).toBeVisible();
    await expect(
      canvas.getByRole("link", { name: /Alex Novak.*Admin/u }),
    ).toBeVisible();
  },
};

export const FreshAdminGrantCanceled: Story = {
  name: "Cancel the fresh admin grant",
  render: () => <FreshAdminGrant />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole("button", { name: "Cancel" }));
    await expect(
      await canvas.findByRole("link", { name: /Priya Nair.*Member/u }),
    ).toBeVisible();
    await expect(
      canvas.getByLabelText("Priya’s role revision"),
    ).toHaveTextContent(`${world.org.slug} · Jordan Ellis · Priya Nair · 1`);
    await expect(canvas.queryByText("Priya Nair is now an admin.")).toBeNull();
  },
};

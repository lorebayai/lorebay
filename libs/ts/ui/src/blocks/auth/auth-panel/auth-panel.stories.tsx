import type { Meta, StoryObj } from "@storybook/react-vite";
import { Button } from "../../../primitives/button";
import { Field, FieldDescription, FieldLabel } from "../../../primitives/field";
import { Input } from "../../../primitives/input";
import { Link } from "../../../primitives/link";
import { Notice } from "../../../primitives/notice";
import {
  PasswordInput,
  PasswordInputControl,
  PasswordInputToggle,
} from "../../../primitives/password-input";
import { OAuthButton, OAuthButtons } from "../oauth-buttons";
import { sampleProviders } from "../oauth-buttons/oauth-buttons.examples";
import { OrDivider } from "../or-divider";
import { AuthPanel, AuthPanelFieldLabel } from "./auth-panel";
import { AuthPanelLoading } from "./auth-panel-loading";
import styles from "./auth-panel.module.css";

const meta = {
  title: "Blocks/Auth/AuthPanel",
  component: AuthPanel,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    fullScreen: true,
    title: "Sign in",
    footer: (
      <>
        New to Lorebay? <Link href="/sign-up">Create an account</Link>
      </>
    ),
  },
} satisfies Meta<typeof AuthPanel>;

export default meta;
type Story = StoryObj<typeof meta>;

function EmailField({ defaultValue }: { defaultValue?: string }) {
  return (
    <Field name="email">
      <FieldLabel>Email</FieldLabel>
      <Input
        type="email"
        autoComplete="email"
        defaultValue={defaultValue}
        aria-required
      />
    </Field>
  );
}

function PasswordField({ signingUp }: { signingUp?: boolean }) {
  return (
    <Field name="password">
      <AuthPanelFieldLabel
        aside={
          !signingUp ? (
            <Link href="/forgot-password">Forgot your password?</Link>
          ) : undefined
        }
      >
        <FieldLabel>Password</FieldLabel>
      </AuthPanelFieldLabel>
      <PasswordInput
        autoComplete={signingUp ? "new-password" : "current-password"}
      >
        <PasswordInputControl aria-required />
        <PasswordInputToggle />
      </PasswordInput>
    </Field>
  );
}

const providerChoices = (
  <>
    <OAuthButtons>
      {sampleProviders.map((provider) => (
        <OAuthButton key={provider.id} provider={provider}>
          {`Continue with ${provider.name}`}
        </OAuthButton>
      ))}
    </OAuthButtons>
    <OrDivider>or</OrDivider>
  </>
);

function CredentialsForm({
  email,
  signingUp,
  busy,
}: {
  email?: string;
  signingUp?: boolean;
  busy?: boolean;
}) {
  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
      }}
    >
      <div className={styles.fields}>
        {signingUp && (
          <Field name="name">
            <FieldLabel>Name</FieldLabel>
            <Input autoComplete="name" aria-required />
          </Field>
        )}
        <EmailField defaultValue={email} />
        <PasswordField signingUp={signingUp} />
      </div>
      <Button
        type="submit"
        variant="primary"
        size="lg"
        loading={busy}
        loadingLabel={signingUp ? "Creating your account…" : "Signing in…"}
      >
        {signingUp ? "Sign up" : "Sign in"}
      </Button>
    </form>
  );
}

export const SignIn: Story = {
  args: {
    children: (
      <>
        {providerChoices}
        <CredentialsForm />
      </>
    ),
  },
};

export const SignUp: Story = {
  args: {
    title: "Sign up",
    footer: (
      <>
        Already have an account? <Link href="/sign-in">Sign in</Link>
      </>
    ),
    children: (
      <>
        {providerChoices}
        <CredentialsForm signingUp />
      </>
    ),
  },
};

export const ForgotPassword: Story = {
  args: {
    title: "Reset your password",
    footer: <Link href="/sign-in">Back to sign in</Link>,
    children: (
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
        }}
      >
        <EmailField />
        <Button type="submit" variant="primary" size="lg">
          Send the link
        </Button>
      </form>
    ),
  },
};

export const NewPassword: Story = {
  args: {
    title: "Set a new password",
    footer: undefined,
    children: (
      <form
        className={styles.form}
        onSubmit={(event) => {
          event.preventDefault();
        }}
      >
        <Field name="password">
          <FieldLabel>New password</FieldLabel>
          <PasswordInput autoComplete="new-password">
            <PasswordInputControl aria-required />
            <PasswordInputToggle />
          </PasswordInput>
          <FieldDescription>At least 8 characters</FieldDescription>
        </Field>
        <Button type="submit" variant="primary" size="lg">
          Save password
        </Button>
      </form>
    ),
  },
};

export const Busy: Story = {
  args: {
    status: "Signing in…",
    children: (
      <>
        {providerChoices}
        <CredentialsForm busy />
      </>
    ),
  },
};

export const WithError: Story = {
  args: {
    children: (
      <>
        <Notice
          variant="tinted"
          tone="danger"
          role="alert"
          title="Couldn’t sign in"
        >
          That email and password don’t match. Try again, or reset your
          password.
        </Notice>
        {providerChoices}
        <CredentialsForm email="elena@rowanfield.example" />
      </>
    ),
  },
};

export const OnPhone: Story = {
  ...SignIn,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};

export const LongContent: Story = {
  ...OnPhone,
  args: {
    title: "Sign in to Rowanfield Research and Platform Engineering",
    description:
      "Use your Rowanfield account to read Crew setup for dispatchers and review Crew release checklist.",
    children: (
      <>
        {providerChoices}
        <CredentialsForm email="elena.ortiz-release-coordination@rowanfield.example" />
      </>
    ),
  },
};

export const Loading: Story = {
  render: () => <AuthPanelLoading label="Loading Sign in…" />,
};

export const Embedded: Story = {
  ...SignIn,
  args: { ...SignIn.args, fullScreen: false },
  decorators: [
    (Story) => (
      <div className={styles.storyFrame}>
        <Story />
      </div>
    ),
  ],
};

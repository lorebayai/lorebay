import type { Meta, StoryObj } from "@storybook/react-vite";
import { KeyRound, Monitor, UserRound } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { sampleProviders } from "../../blocks/auth/oauth-buttons/oauth-buttons.examples";
import { SettingsRow } from "../../patterns/settings-row";
import { Button } from "../../primitives/button";
import { Input } from "../../primitives/input";
import { Spinner } from "../../primitives/spinner";
import { ProviderMark, type SignInMethod } from "../account/provider-mark";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import {
  BrowserSettings,
  CurrentBrowser,
  Mono,
  NotificationRows,
  NotificationSettings,
  OnlyBrowserFooter,
  OpenButton,
  SettingsScene,
  SettingsTray,
  TwoStepSignIn,
  phoneViewport,
  type Layout,
  type SaveState,
} from "./settings-row-states";
import styles from "./settings-row-stories.module.css";

const meta = {
  title: "Product/Compositions/SettingsRow",
  args: { variant: "columns" },
  parameters: { controls: { include: ["variant"] } },
  argTypes: { variant: { control: "radio", options: ["columns", "stacked"] } },
} satisfies Meta<{ variant: Layout }>;

export default meta;
type Story = StoryObj<{ variant: Layout }>;

const worstPerson = world.worstCase.long;

function signInMethod(id: string): SignInMethod {
  if (id === "password") return { kind: "password" };
  const provider = sampleProviders.find((item) => item.id === id);
  if (!provider)
    throw new Error("The sign-in mark requires a sample provider.");
  return { kind: "provider", provider };
}

function RowScene({
  variant,
  children,
}: {
  variant: Layout;
  children: Parameters<typeof SettingsScene>[0]["children"];
}) {
  return (
    <SettingsScene className={styles.example}>
      {(notify) => (
        <div
          className={styles.scene}
          data-narrow={variant === "stacked" || undefined}
        >
          {children(notify)}
        </div>
      )}
    </SettingsScene>
  );
}

function NameSettings({
  variant,
  initialState,
}: {
  variant: Layout;
  initialState: SaveState;
}) {
  const [name, setName] = useState(world.me.name);
  const [phase, setPhase] = useState<SaveState | "editing" | "idle">(
    initialState,
  );
  const input = useRef<HTMLInputElement>(null);
  const saveButton = useRef<HTMLButtonElement>(null);
  const timer = useRef<number>(undefined);
  const inputId = useId();

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  function save() {
    if (phase !== "editing") return;
    setPhase("saving");
    timer.current = window.setTimeout(() => {
      if (document.activeElement === saveButton.current) {
        input.current?.focus({ preventScroll: true });
      }
      setPhase("saved");
      timer.current = window.setTimeout(() => {
        setPhase("idle");
      }, 1600);
    }, 700);
  }

  return (
    <SettingsTray heading="Profile" icon={UserRound}>
      <SettingsRow
        variant={variant}
        label={<label htmlFor={inputId}>Name</label>}
        value={
          <Input
            id={inputId}
            className={styles.editor}
            value={name}
            ref={input}
            onValueChange={(value) => {
              window.clearTimeout(timer.current);
              setName(value);
              setPhase("editing");
            }}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.nativeEvent.isComposing) {
                event.preventDefault();
                save();
              }
            }}
          />
        }
        saveState={phase === "saved" ? "saved" : undefined}
        saveAnnouncement="Name saved"
        action={
          phase === "editing" || phase === "saving" ? (
            <Button
              ref={saveButton}
              onClick={save}
              disabled={phase === "saving"}
              focusableWhenDisabled
              aria-busy={phase === "saving"}
            >
              {phase === "saving" ? (
                <span className={styles.busy}>
                  <Spinner className={styles.busySpinner} />
                  Saving
                </span>
              ) : (
                "Save"
              )}
            </Button>
          ) : undefined
        }
      />
    </SettingsTray>
  );
}

function SaveExample({
  variant,
  state,
}: {
  variant: Layout;
  state: SaveState;
}) {
  return (
    <RowScene variant={variant}>
      {() => (
        <>
          <NameSettings variant={variant} initialState={state} />
          <NotificationRows variant={variant} state={state} />
        </>
      )}
    </RowScene>
  );
}

export const ThreeColumns: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => <TwoStepSignIn variant={variant} notify={notify} />}
    </RowScene>
  ),
};

export const Stacked: Story = {
  args: { variant: "stacked" },
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => <TwoStepSignIn variant={variant} notify={notify} />}
    </RowScene>
  ),
};

export const DisabledWithReason: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => (
        <>
          <SettingsTray
            heading="Ways to sign in"
            icon={KeyRound}
            description="Any one of these signs you in."
          >
            <SettingsRow
              variant={variant}
              leading={
                <ProviderMark method={signInMethod("password")} decorative />
              }
              label="Email and password"
              value="Not set"
              action={<OpenButton notify={notify}>Set a password</OpenButton>}
            />
            <SettingsRow
              variant={variant}
              leading={
                <ProviderMark method={signInMethod("google")} decorative />
              }
              label="Google"
              value={world.me.email}
              reason="You can't unlink your only way to sign in."
            />
            <SettingsRow
              variant={variant}
              leading={
                <ProviderMark method={signInMethod("github")} decorative />
              }
              label="GitHub"
              value="Not linked"
              action={
                <OpenButton opens="Link GitHub" notify={notify}>
                  Link
                </OpenButton>
              }
            />
          </SettingsTray>
          <SettingsTray
            heading="Where you're signed in"
            icon={Monitor}
            footer={<OnlyBrowserFooter />}
          >
            <CurrentBrowser variant={variant} />
          </SettingsTray>
        </>
      )}
    </RowScene>
  ),
};

export const Empty: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => (
        <SettingsTray
          heading="Tokens"
          icon={KeyRound}
          description="A token lets a script act as you in one organization, your personal account or one space."
        >
          <SettingsRow
            variant={variant}
            empty
            value="No tokens yet"
            action={<OpenButton notify={notify}>New token</OpenButton>}
          />
        </SettingsTray>
      )}
    </RowScene>
  ),
};

export const ThisBrowser: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => <BrowserSettings variant={variant} notify={notify} />}
    </RowScene>
  ),
};

export const Saving: Story = {
  render: ({ variant }) => <SaveExample variant={variant} state="saving" />,
};
export const Saved: Story = {
  render: ({ variant }) => <SaveExample variant={variant} state="saved" />,
};

export const WorstCase: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {(notify) => (
        <>
          <SettingsTray heading="Profile" icon={UserRound}>
            <SettingsRow
              variant={variant}
              label="Name"
              value={worstPerson.name}
              action={
                <OpenButton
                  opens="Change name"
                  label="Change name"
                  notify={notify}
                >
                  Change
                </OpenButton>
              }
            />
            <SettingsRow
              variant={variant}
              label="Username"
              value={<Mono>lorebay.example.com/{worstPerson.personal}</Mono>}
              hint="Old links stop working once it changes, and someone else can take the old username only once the change finishes. Your tokens, webhooks, and agents at the new address keep working."
              action={
                <OpenButton
                  opens="Change username"
                  label="Change username"
                  notify={notify}
                >
                  Change
                </OpenButton>
              }
            />
            <SettingsRow
              variant={variant}
              label="Email"
              value={worstPerson.email}
              hint="A link goes to the new address to confirm."
              action={
                <OpenButton
                  opens="Change email"
                  label="Change email"
                  notify={notify}
                >
                  Change
                </OpenButton>
              }
            />
          </SettingsTray>
          <SettingsTray heading="Ways to sign in" icon={KeyRound}>
            <SettingsRow
              variant={variant}
              leading={
                <ProviderMark method={signInMethod("google")} decorative />
              }
              label="Google"
              value={worstPerson.email}
              reason="You can't unlink your only way to sign in."
            />
          </SettingsTray>
          <SettingsTray heading="Where you're signed in" icon={Monitor}>
            <CurrentBrowser
              variant={variant}
              name="Microsoft Edge on Windows 11 Pro for Workstations"
            />
          </SettingsTray>
        </>
      )}
    </RowScene>
  ),
};

export const WithSwitch: Story = {
  render: ({ variant }) => (
    <RowScene variant={variant}>
      {() => <NotificationRows variant={variant} />}
    </RowScene>
  ),
};

export const OnPhone: Story = {
  parameters: { layout: "fullscreen" },
  globals: phoneViewport,
  render: () => (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Me" push={{ back: "Me", title: "Notifications" }}>
        <div className={styles.phoneBody}>
          <p>These apply in every organization.</p>
          <NotificationSettings phone />
        </div>
      </PhoneStoryShell>
    </div>
  ),
};

import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronLeft,
  ChevronRight,
  House,
  Inbox,
  KeyRound,
  Layers,
  List,
  ShieldCheck,
  Smartphone,
  UserRound,
} from "lucide-react";
import { useId, useRef, useState } from "react";
import { expect, userEvent, waitFor, within } from "storybook/test";
import { AppShell } from "../../../blocks/shell/app-shell";
import { Logo } from "../../../brand/logo";
import { Icon } from "../../../icon";
import { FocusedPage } from "../../../patterns/focused-page";
import { SettingsRow } from "../../../patterns/settings-row";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { space, world } from "../../story-data/world";
import {
  BackupCodesPanel,
  MaskedToken,
  maskOnceToken,
  SecretOnceField,
  type OnceBackupCodes,
  type OnceToken,
} from "./secret-once-field";
import appShellStage from "../../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../../styles/cx";
import styles from "./secret-once-field-stories.module.css";

const token = { ...world.newToken, organization: world.org.name };
const longestToken = {
  ...token,
  ...world.worstCase.token,
  organization: world.worstCase.org.name,
};

const recentTokens = world.tokens.map(
  ({ name, space: id, scope, expires, used }) => {
    const tokenSpace = id && space(id)?.name;
    const organization = tokenSpace
      ? `${world.org.name} · ${tokenSpace}`
      : world.org.name;
    return {
      name,
      summary: `${organization} · ${scope} · expires ${expires}`,
      used: `Last used ${used}`,
    };
  },
);

const { backupCodes: recoveryCodes, codesLeft, since } = world.twoStep;

function TokenExample({
  state = "shown",
  worst = false,
}: {
  state?: "shown" | "closed" | "settings";
  worst?: boolean;
}) {
  const fixture = worst ? longestToken : token;
  const counter = useRef(1);
  const trigger = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const [secret, setSecret] = useState<OnceToken | null>(
    state === "shown" ? { ...fixture, id: "1" } : null,
  );
  const [created, setCreated] = useState(
    state === "closed" ? maskOnceToken(fixture.value) : null,
  );
  const [tokens, setTokens] = useState(recentTokens);

  return (
    <div className={styles.stage}>
      <section className={styles.settings} aria-label="Token settings">
        <header className={styles.crumb}>
          Settings <Icon icon={ChevronRight} /> <strong>Tokens</strong>
        </header>
        <div className={styles.body}>
          <Tray aria-labelledby={titleId}>
            <TrayHeader
              icon={KeyRound}
              heading={
                <h2 id={titleId}>
                  Tokens · {tokens.length + Number(!!created)}
                </h2>
              }
              actions={
                <Button
                  ref={trigger}
                  size="sm"
                  onClick={() => {
                    counter.current += 1;
                    setSecret({ ...fixture, id: String(counter.current) });
                  }}
                >
                  New token
                </Button>
              }
            />
            <Card size="tight" className={styles.rows}>
              {created && (
                <SettingsRow
                  label={
                    <>
                      <span className={styles.dot} aria-hidden="true" />
                      <code>{fixture.name}</code>
                    </>
                  }
                  value={`${fixture.organization} · ${fixture.scope} · expires ${fixture.expires}`}
                  hint={
                    <>
                      <MaskedToken masked={created} /> · created now
                    </>
                  }
                  action={
                    <Button
                      onClick={() => {
                        setCreated(null);
                      }}
                      aria-label={`Revoke ${fixture.name}`}
                    >
                      Revoke
                    </Button>
                  }
                />
              )}
              {tokens.map(({ name, summary, used }) => (
                <SettingsRow
                  key={name}
                  label={<code>{name}</code>}
                  value={summary}
                  hint={used}
                  action={
                    <Button
                      onClick={() => {
                        setTokens(tokens.filter((item) => item.name !== name));
                      }}
                      aria-label={`Revoke ${name}`}
                    >
                      Revoke
                    </Button>
                  }
                />
              ))}
            </Card>
          </Tray>
        </div>
      </section>
      <SecretOnceField
        variant="token"
        secret={secret}
        returnFocus={trigger}
        onDismiss={() => {
          setCreated(maskOnceToken(fixture.value));
          setSecret(null);
        }}
      />
      <VisuallyHidden role="status">
        {created &&
          `Token ${fixture.name} created. It shows as ${created} from now on.`}
      </VisuallyHidden>
    </div>
  );
}

const tabs = [
  { id: "home", label: "Home", icon: House },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "spaces", label: "Spaces", icon: Layers },
  { id: "me", label: "Me", icon: UserRound, current: true },
];

const security = "Sign-in & security";

function BackupExample({
  state = "shown",
  phone = false,
  stage,
}: {
  state?: "shown" | "closed" | "settings";
  phone?: boolean;
  stage?: "authenticator-setup";
}) {
  const counter = useRef(1);
  const trigger = useRef<HTMLButtonElement>(null);
  const titleId = useId();
  const [showSecurity, setShowSecurity] = useState(true);
  const [twoStep, setTwoStep] = useState(true);
  const [secret, setSecret] = useState<OnceBackupCodes | null>(
    state === "shown" ? { id: "1", values: recoveryCodes } : null,
  );
  const [saved, setSaved] = useState(state === "closed");

  const tray = (
    <Tray aria-labelledby={titleId}>
      <TrayHeader
        icon={ShieldCheck}
        heading={<h2 id={titleId}>Two-step sign-in</h2>}
      />
      <Card size="tight" className={styles.rows}>
        <SettingsRow
          variant={phone ? "stacked" : "columns"}
          leading={<Icon icon={Smartphone} />}
          label="Authenticator app"
          value={twoStep ? `On since ${since}` : "Off"}
          action={
            <Button
              onClick={() => {
                setTwoStep(!twoStep);
              }}
            >
              {twoStep ? "Remove" : "Turn on"}
            </Button>
          }
        />
        {twoStep && (
          <SettingsRow
            variant={phone ? "stacked" : "columns"}
            leading={<Icon icon={List} />}
            label={
              <>
                {saved && <span className={styles.dot} aria-hidden="true" />}
                Backup codes
              </>
            }
            value={
              <>
                <code>{saved ? recoveryCodes.length : codesLeft}</code> of{" "}
                <code>{recoveryCodes.length}</code> left
              </>
            }
            hint={saved ? "New today" : undefined}
            action={
              <Button
                ref={trigger}
                onClick={() => {
                  counter.current += 1;
                  setSecret({
                    id: String(counter.current),
                    values: recoveryCodes,
                  });
                }}
              >
                New codes
              </Button>
            }
          />
        )}
      </Card>
    </Tray>
  );

  return (
    <>
      {phone ? (
        <AppShell
          className={cx(appShellStage.stage, styles.phone)}
          areas={tabs}
          phoneTabs={tabs}
          breadcrumb={showSecurity ? security : "Me"}
          phoneIdentity={() => (
            <h1 className={styles.phoneTitle}>
              {showSecurity ? security : "Me"}
            </h1>
          )}
          search={() => null}
          back={
            showSecurity && (
              <Button
                className={styles.back}
                variant="ghost"
                leadingIcon={ChevronLeft}
                onClick={() => {
                  setShowSecurity(false);
                }}
              >
                Me
              </Button>
            )
          }
        >
          {showSecurity ? (
            tray
          ) : (
            <Button
              onClick={() => {
                setShowSecurity(true);
              }}
            >
              {security}
            </Button>
          )}
        </AppShell>
      ) : (
        <div className={styles.stage}>
          <section className={styles.settings} aria-label="Security settings">
            <header className={styles.crumb}>
              Settings <Icon icon={ChevronRight} /> <strong>{security}</strong>
            </header>
            <div className={styles.body}>{tray}</div>
          </section>
        </div>
      )}
      <SecretOnceField
        variant="backup-codes"
        stage={stage}
        presentation={phone ? "sheet" : "dialog"}
        secret={secret}
        returnFocus={trigger}
        onDismiss={() => {
          setSaved(true);
          setSecret(null);
        }}
      />
      <VisuallyHidden role="status">
        {saved && "Backup codes saved. Your old codes no longer work."}
      </VisuallyHidden>
    </>
  );
}

const meta = {
  title: "Product/Account/SecretOnceField",
  component: SecretOnceField,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SecretOnceField>;
export default meta;
type Story = StoryObj;

export const TokenShown: Story = { render: () => <TokenExample /> };
export const TokenCreation: Story = {
  render: () => <TokenExample state="settings" />,
};
export const TokenCopied: Story = {
  ...TokenShown,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Copy token$/ }),
    );
    await canvas.findByText("Copied. It won't be shown again.");
  },
};
export const TokenDoneBeforeCopy: Story = {
  ...TokenShown,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(await canvas.findByRole("button", { name: "Done" }));
    await canvas.findByText("You haven't copied it. Close anyway?");
  },
};
export const TokenAfterClose: Story = {
  render: () => <TokenExample state="closed" />,
};
export const WorstCase: Story = { render: () => <TokenExample worst /> };

export const BackupCodesShown: Story = { render: () => <BackupExample /> };
export const BackupCodesCopied: Story = {
  ...BackupCodesShown,
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Copy$/ }),
    );
    await waitFor(() =>
      expect(
        canvas.getByRole("button", { name: "I saved them" }),
      ).toBeEnabled(),
    );
  },
};
export const BackupCodesCopyFailed: Story = {
  ...BackupCodesShown,
  beforeEach: () => {
    const saved = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText: () => Promise.reject(new Error("Clipboard denied")),
      },
    });
    return () => {
      if (saved) Object.defineProperty(navigator, "clipboard", saved);
      else Reflect.deleteProperty(navigator, "clipboard");
    };
  },
  play: async ({ canvasElement }) => {
    const canvas = within(canvasElement);
    await userEvent.click(
      await canvas.findByRole("button", { name: /^Copy$/ }),
    );
    await canvas.findByText("Couldn't copy");
  },
};
export const BackupCodesAfterClose: Story = {
  render: () => <BackupExample state="closed" />,
};
export const OnPhone: Story = {
  render: () => <BackupExample phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const TokenOnPhone: Story = {
  ...TokenShown,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const TokenDoneBeforeCopyOnPhone: Story = {
  ...TokenDoneBeforeCopy,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AuthenticatorSetup: Story = {
  render: () => <BackupExample stage="authenticator-setup" />,
};
export const AuthenticatorSetupOnPhone: Story = {
  render: () => <BackupExample stage="authenticator-setup" phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const BackupCodesOnAPage: Story = {
  render: () => (
    <FocusedPage
      fullScreen
      appearance="outcome"
      brand={<Logo />}
      title={<h1>Save your backup codes</h1>}
      titleSize="section"
    >
      <BackupCodesPanel codes={recoveryCodes} />
    </FocusedPage>
  ),
};
export const BackupCodesOnAPhonePage: Story = {
  ...BackupCodesOnAPage,
  globals: { viewport: { value: "phone", isRotated: false } },
};

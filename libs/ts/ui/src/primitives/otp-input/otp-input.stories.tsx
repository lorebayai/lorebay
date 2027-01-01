import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useId, useRef, useState } from "react";
import { Card } from "../card";
import { BackupCodeInput } from "./backup-code-input";
import {
  appCodePrompt,
  AppCodeExample,
  demoAppCode,
  demoBackupCode,
  PhoneCodeExample,
  useBackupCodeExample,
} from "./otp-input.examples";
import styles from "./otp-input-stories.module.css";
import { OtpInput, type OtpInputStatus } from "./otp-input";

const meta = {
  title: "Primitives/OtpInput",
  component: OtpInput,
  subcomponents: { BackupCodeInput },
  tags: ["autodocs"],
} satisfies Meta<typeof OtpInput>;
export default meta;
type Story = StoryObj;

function BackupExample({
  labelId,
  initialStatus = "idle",
}: {
  labelId: string;
  initialStatus?: OtpInputStatus;
}) {
  const { status, edit, verify } = useBackupCodeExample(initialStatus);
  return (
    <BackupCodeInput
      aria-labelledby={labelId}
      defaultValue={
        initialStatus === "done"
          ? demoBackupCode
          : initialStatus === "wrong"
            ? "4f7k-2m9a"
            : undefined
      }
      status={status}
      message={
        status === "done" ? "Signed in. 9 backup codes left." : undefined
      }
      incompleteMessage={`A backup code has 8 characters, like ${demoBackupCode}.`}
      onValueChange={edit}
      onVerify={verify}
    />
  );
}

function SignInExample({
  initialStatus = "idle",
  code = "",
  initialBackup = false,
  disabled = false,
  wrongMessage,
}: {
  initialStatus?: OtpInputStatus;
  code?: string;
  initialBackup?: boolean;
  disabled?: boolean;
  wrongMessage?: string;
}) {
  const appLabelId = useId();
  const backupLabelId = useId();
  const [backup, setBackup] = useState(initialBackup);
  const movedFocus = useRef(false);
  const appPane = useRef<HTMLDivElement>(null);
  const backupPane = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!movedFocus.current) return;
    const pane = backup ? backupPane.current : appPane.current;
    pane?.querySelector("input")?.focus({ preventScroll: true });
  }, [backup]);

  return (
    <main className={styles.stage}>
      <Card className={styles.card}>
        <div hidden={backup} ref={appPane}>
          <div className={styles.pane}>
            <h2>Two-step sign-in</h2>
            <p id={appLabelId} className={styles.help}>
              {appCodePrompt}
            </p>
            <AppCodeExample
              aria-labelledby={appLabelId}
              defaultValue={code}
              initialStatus={initialStatus}
              disabled={disabled}
              wrongMessage={wrongMessage}
            />
            <button
              className={styles.swap}
              type="button"
              onClick={() => {
                movedFocus.current = true;
                setBackup(true);
              }}
            >
              Use a backup code instead
            </button>
          </div>
        </div>
        <div hidden={!backup} ref={backupPane}>
          <div className={styles.pane}>
            <h2>Use a backup code</h2>
            <p id={backupLabelId} className={styles.help}>
              Each backup code works once.
            </p>
            <BackupExample
              labelId={backupLabelId}
              initialStatus={initialBackup ? initialStatus : "idle"}
            />
            {!initialBackup && (
              <button
                className={styles.swap}
                type="button"
                onClick={() => {
                  setBackup(false);
                }}
              >
                Use your authenticator app
              </button>
            )}
          </div>
        </div>
      </Card>
      <p className={styles.caption}>
        {initialBackup
          ? `Demo: ${demoBackupCode} passes.`
          : `Demo: ${demoAppCode} passes. Paste it to watch every box fill.`}
      </p>
    </main>
  );
}

export const Empty: Story = { render: () => <SignInExample /> };
export const Typing: Story = { render: () => <SignInExample code="246" /> };
export const Verifying: Story = {
  render: () => <SignInExample initialStatus="verifying" code={demoAppCode} />,
};
export const WrongCode: Story = {
  render: () => <SignInExample initialStatus="wrong" code="246801" />,
};
export const Locked: Story = {
  render: () => <SignInExample initialStatus="locked" />,
};
export const Done: Story = {
  render: () => <SignInExample initialStatus="done" code={demoAppCode} />,
};
export const Disabled: Story = { render: () => <SignInExample disabled /> };
export const BackupCode: Story = {
  render: () => <SignInExample initialBackup />,
};
export const BackupCodeWrong: Story = {
  render: () => <SignInExample initialBackup initialStatus="wrong" />,
};
export const BackupCodeDone: Story = {
  render: () => <SignInExample initialBackup initialStatus="done" />,
};
export const LongFeedback: Story = {
  render: () => (
    <SignInExample
      code="246801"
      initialStatus="wrong"
      wrongMessage="That code didn't work. Check that your authenticator is showing the latest code for Müller GmbH and try again."
    />
  ),
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const OnPhone: Story = {
  render: () => <PhoneCodeExample />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Setup: Story = {
  tags: ["rtl"],
  render: () => (
    <main className={styles.stage}>
      <Card className={styles.card}>
        <OtpInput
          variant="setup"
          aria-label={appCodePrompt}
          defaultValue={demoAppCode.slice(0, 4)}
          hideFeedback
        />
      </Card>
    </main>
  ),
};

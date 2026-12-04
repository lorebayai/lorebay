import {
  Bell,
  ChevronRight,
  Inbox,
  List,
  Lock,
  Mail,
  Monitor,
  ShieldCheck,
  Smartphone,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import {
  SettingsRow,
  type SettingsRowProps,
} from "../../patterns/settings-row";
import { Button, type ButtonProps } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Link } from "../../primitives/link";
import { Spinner } from "../../primitives/spinner";
import { Switch, SwitchThumb } from "../../primitives/switch";
import {
  createToaster,
  Toast,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { Tray, TrayHeader } from "../../primitives/tray";
import { world } from "../story-data/world";
import styles from "./settings-row-stories.module.css";

export type Layout = SettingsRowProps["variant"];
export type SaveState = SettingsRowProps["saveState"];
export type Notify = (message: string) => void;
export const phoneViewport = { viewport: { value: "phone", isRotated: false } };
const tokenCount = String(world.tokens.length);

export function Mono({ children }: { children: ReactNode }) {
  return <span className={styles.mono}>{children}</span>;
}

export function SettingsTray({
  heading,
  icon,
  description,
  children,
  footer,
  actions,
  tight = false,
}: {
  heading: string;
  icon: LucideIcon;
  description?: string;
  children?: ReactNode;
  footer?: ReactNode;
  actions?: ReactNode;
  tight?: boolean;
}) {
  const titleId = useId();
  return (
    <Tray aria-labelledby={titleId}>
      <TrayHeader
        icon={icon}
        heading={<h2 id={titleId}>{heading}</h2>}
        actions={actions}
      />
      <Card size={tight ? "tight" : "default"} className={styles.sheet}>
        {description && <p className={styles.description}>{description}</p>}
        {children != null && <div>{children}</div>}
        {footer != null && <div className={styles.footer}>{footer}</div>}
      </Card>
    </Tray>
  );
}

export function SettingsScene({
  children,
  className,
}: {
  children: (notify: Notify) => ReactNode;
  className?: string;
}) {
  const [toaster] = useState(() => createToaster());
  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );

  return (
    <div className={className}>
      {children(toaster)}
      <ToastRegion align="center" toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    </div>
  );
}

export function OpenButton({
  children,
  opens,
  notify,
  label,
  size,
  variant,
}: {
  children: string;
  opens?: string;
  notify: Notify;
  label?: string;
  size?: ButtonProps["size"];
  variant?: ButtonProps["variant"];
}) {
  return (
    <Button
      aria-label={label}
      size={size}
      variant={variant}
      onClick={() => {
        notify(`Opens ${opens ?? children}.`);
      }}
    >
      {children}
    </Button>
  );
}

export function CurrentBrowser({
  variant,
  name = "Chrome on macOS",
}: {
  variant: Layout;
  name?: string;
}) {
  return (
    <SettingsRow
      variant={variant}
      leading={<Icon icon={Monitor} />}
      label={name}
      value={<strong className={styles.current}>This browser</strong>}
    />
  );
}

function OnlyBrowserReason({ id }: { id: string }) {
  return (
    <span className={styles.reason} id={id}>
      <Icon icon={Lock} />
      Only this browser is signed in.
    </span>
  );
}

export function OnlyBrowserFooter() {
  const reasonId = useId();
  return (
    <>
      <Button disabled focusableWhenDisabled aria-describedby={reasonId}>
        Sign out everywhere else
      </Button>
      <OnlyBrowserReason id={reasonId} />
    </>
  );
}

export function BrowserSettings({
  variant,
  notify,
  signedOut = false,
  onSignOut,
}: {
  variant: Layout;
  notify: Notify;
  signedOut?: boolean;
  onSignOut?: () => void;
}) {
  const [phase, setPhase] = useState<"idle" | "pending" | "leaving" | "done">(
    "idle",
  );
  const signOutButton = useRef<HTMLButtonElement>(null);
  const agentsButton = useRef<HTMLButtonElement>(null);
  const reasonId = useId();

  useEffect(() => {
    if (phase === "pending") {
      const timer = window.setTimeout(() => {
        setPhase("leaving");
      }, 700);
      return () => {
        window.clearTimeout(timer);
      };
    }
    if (phase === "leaving") {
      const reduced =
        window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
        document.documentElement.dataset.motion === "reduce";
      const timer = window.setTimeout(
        () => {
          if (document.activeElement === agentsButton.current) {
            signOutButton.current?.focus({ preventScroll: true });
          }
          setPhase("done");
          notify(
            `Signed out 2 other browsers and all CLI sessions. Your ${tokenCount} tokens ended and your webhooks are paused. Agents stay connected.`,
          );
        },
        reduced ? 0 : 220,
      );
      return () => {
        window.clearTimeout(timer);
      };
    }
  }, [phase, notify]);

  const signingOut = phase === "pending" || phase === "leaving";
  const done = phase === "done" || (signedOut && !signingOut);

  return (
    <SettingsTray
      heading="Where you're signed in"
      icon={Monitor}
      footer={
        <>
          <Button
            ref={signOutButton}
            disabled={phase !== "idle" || done}
            focusableWhenDisabled
            aria-busy={signingOut}
            aria-describedby={done ? reasonId : undefined}
            onClick={() => {
              setPhase("pending");
              onSignOut?.();
            }}
          >
            {signingOut ? (
              <span className={styles.busy}>
                <Spinner className={styles.busySpinner} />
                Signing out
              </span>
            ) : (
              "Sign out everywhere else"
            )}
          </Button>
          {done ? (
            <OnlyBrowserReason id={reasonId} />
          ) : (
            <>
              <span>
                Signs out your other browsers and CLI sessions now. Ends your{" "}
                {tokenCount} tokens and pauses your webhooks.
              </span>
              <span className={styles.agents}>
                Agents stay connected ·{" "}
                <Link
                  render={<button ref={agentsButton} type="button" />}
                  className={styles.agentLink}
                  onClick={() => {
                    notify("Opens My agents.");
                  }}
                >
                  My agents
                  <Icon icon={ChevronRight} />
                </Link>
              </span>
            </>
          )}
        </>
      }
    >
      <CurrentBrowser variant={variant} />
      {!done && (
        <>
          <SettingsRow
            variant={variant}
            className={styles.browser}
            data-leaving={phase === "leaving" ? "" : undefined}
            leading={<Icon icon={Smartphone} />}
            label="Safari on iOS"
            value="Signed in 2 d ago"
          />
          <SettingsRow
            variant={variant}
            className={styles.browser}
            data-leaving={phase === "leaving" ? "" : undefined}
            leading={<Icon icon={Monitor} />}
            label="Firefox on Windows"
            value="Signed in Oct 30"
          />
        </>
      )}
    </SettingsTray>
  );
}

export function TwoStepSignIn({
  variant,
  notify,
  phone = false,
}: {
  variant?: Layout;
  notify: Notify;
  phone?: boolean;
}) {
  return (
    <SettingsTray
      heading="Two-step sign-in"
      icon={ShieldCheck}
      description={
        phone ? undefined : "A code from your phone after every sign-in."
      }
    >
      <SettingsRow
        variant={variant}
        leading={<Icon icon={Smartphone} />}
        label="Authenticator app"
        value={`On since ${world.twoStep.since}`}
        action={
          <OpenButton opens="Remove two-step sign-in" notify={notify}>
            Remove
          </OpenButton>
        }
      />
      <SettingsRow
        variant={variant}
        leading={<Icon icon={List} />}
        label="Backup codes"
        value={
          <>
            <Mono>{world.twoStep.codesLeft}</Mono> of{" "}
            <Mono>{world.twoStep.backupCodes.length}</Mono> left
          </>
        }
        action={
          <OpenButton opens="Save your backup codes" notify={notify}>
            New codes
          </OpenButton>
        }
      />
    </SettingsTray>
  );
}

const waitingOnYou = {
  label: "Email me at once",
  value: "When something waits on me",
  hint: "When off, requests still show in your Inbox and the digest.",
};
const sendDigest = {
  label: "Send the digest",
  value: "Daily at 8:00, New York time",
};

function NotificationRow({
  label,
  value,
  hint,
  variant,
  initialState,
}: {
  label: string;
  value?: string;
  hint?: string;
  variant?: Layout;
  initialState?: SaveState;
}) {
  const [checked, setChecked] = useState(initialState == null);
  const [saveState, setSaveState] = useState(initialState);
  const timeout = useRef<number>(undefined);
  const id = useId();
  useEffect(
    () => () => {
      window.clearTimeout(timeout.current);
    },
    [],
  );

  return (
    <SettingsRow
      variant={variant}
      label={<label htmlFor={id}>{label}</label>}
      value={value}
      hint={hint}
      saveState={saveState}
      saveAnnouncement={
        saveState === "saved"
          ? `${label} ${checked ? "on" : "off"}. Saved`
          : undefined
      }
      action={
        <Switch
          id={id}
          checked={checked}
          onCheckedChange={(next) => {
            window.clearTimeout(timeout.current);
            setChecked(next);
            setSaveState("saving");
            timeout.current = window.setTimeout(() => {
              setSaveState("saved");
              timeout.current = window.setTimeout(() => {
                setSaveState(undefined);
              }, 1600);
            }, 700);
          }}
        >
          <SwitchThumb />
        </Switch>
      }
    />
  );
}

export function NotificationRows({
  variant,
  state,
}: {
  variant?: Layout;
  state?: SaveState;
}) {
  return (
    <SettingsTray
      heading="Notifications"
      icon={Bell}
      description="These apply in every organization."
    >
      <NotificationRow
        {...waitingOnYou}
        variant={variant}
        initialState={state}
      />
      <NotificationRow {...sendDigest} variant={variant} />
    </SettingsTray>
  );
}

export function NotificationSettings({ phone = false }: { phone?: boolean }) {
  const variant = phone ? "stacked" : undefined;
  return (
    <>
      <SettingsTray heading="Waiting on you" icon={Inbox}>
        <NotificationRow {...waitingOnYou} variant={variant} />
      </SettingsTray>
      <SettingsTray heading="Digest" icon={Mail}>
        <NotificationRow {...sendDigest} variant={variant} />
        <NotificationRow label="Skip days with nothing new" variant={variant} />
      </SettingsTray>
      <SettingsTray
        heading="Always sent"
        icon={Lock}
        description="Security, your exports, answers to your requests, copies of decisions recorded in your name, and changes to your access."
      />
    </>
  );
}

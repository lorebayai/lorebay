import type { Meta, StoryObj } from "@storybook/react-vite";
import { useLayoutEffect, useRef, useState } from "react";
import { within } from "storybook/test";
import { Breadcrumb } from "../../patterns/breadcrumb";
import {
  DangerZone,
  DangerZoneBlocked,
  DangerZoneConfirmation,
  DangerZoneConsequences,
  DangerZoneCounts,
  DangerZoneTypedConfirmation,
  type DangerZoneConsequence,
} from "../../patterns/danger-zone";
import styles from "../../patterns/danger-zone/danger-zone-stories.module.css";
import { SettingsRow } from "../../patterns/settings-row";
import { Button } from "../../primitives/button";
import { Link } from "../../primitives/link";
import { ToastRegion, createToaster } from "../../primitives/toast";
import { AgentMark } from "../shared/agent-mark";
import { agent, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/DangerZone",
  component: DangerZone,
  args: { title: "Danger zone", children: null },
  parameters: { layout: "padded" },
} satisfies Meta<typeof DangerZone>;

export default meta;
type Story = StoryObj<typeof meta>;

const { me } = world;
const vendorPayments = {
  name: "Vendor payments",
  slug: "vendor-payments",
  goals: 6,
  tasks: 13,
  entries: 14,
  files: 412,
  members: 8,
  agents: 4,
};
const worst = {
  name: "Northwind Industries Holdings International",
  slug: "northwind-industries-holdings-international",
  goals: 0,
  tasks: 312,
  entries: 41,
  files: 1284,
  members: 1284,
  agents: 1,
};
const adminLock =
  "The server's configuration names you an admin. Change it there first.";
const pinecrest = "Pinecrest";
const countFormat = new Intl.NumberFormat("en-US");

function count(value: number, one: string, many: string) {
  return (
    <>
      <span className={styles.mono}>{countFormat.format(value)}</span>{" "}
      {value === 1 ? one : many}
    </>
  );
}

function pause(milliseconds: number) {
  return new Promise<void>((resolve) => setTimeout(resolve, milliseconds));
}

function Counts({ target }: { target: typeof vendorPayments }) {
  const items = [
    { id: "goals", single: "goal", value: target.goals },
    { id: "tasks", single: "task", value: target.tasks },
    { id: "entries", single: "entry", value: target.entries },
    { id: "files", single: "file", value: target.files },
    { id: "members", single: "member", value: target.members },
    { id: "agents", single: "agent", value: target.agents },
  ];
  return (
    <DangerZoneCounts
      items={items
        .filter(({ value }) => value > 0)
        .map(({ id, single, value }) => ({
          id,
          label: value === 1 ? single : id,
          value: countFormat.format(value),
        }))}
    />
  );
}

function ExportDialog({
  trigger,
  onDone,
  defaultOpen,
}: {
  trigger: React.ReactElement<Record<string, unknown>>;
  onDone: () => void;
  defaultOpen?: boolean;
}) {
  return (
    <DangerZoneConfirmation
      targetId={me.personal}
      trigger={trigger}
      title="Export my spaces"
      description="One ZIP file of your Personal namespace's spaces, with their Knowledge, goals, tasks and files."
      confirmLabel="Start the export"
      cancelLabel="Cancel"
      pendingLabel="Starting"
      defaultOpen={defaultOpen}
      onConfirm={async () => {
        await pause(700);
        onDone();
      }}
    >
      <p className={styles.secondary}>
        Sign in again to start the export. Follow its progress here. When it's
        ready, choose Save and sign in again to download it.
      </p>
    </DangerZoneConfirmation>
  );
}

const harbor = agent("harbor");
const tide = agent("tide");
const personalTokens = world.tokens.filter(({ space }) => !space).length;
const rowanfieldTokens = world.tokens.length - personalTokens;
const personalInventory = [
  { id: "spaces", label: "spaces", value: 2 },
  { id: "goals", label: "goals", value: 5 },
  { id: "files", label: "files", value: 32 },
  { id: "agents", label: "agent", value: 1 },
  { id: "tokens", label: "token", value: personalTokens },
];

const accountConsequences: DangerZoneConsequence[] = [
  {
    id: "goes",
    label: "Goes",
    content: (
      <>
        <p>Your Personal namespace, {me.personal}</p>
        <DangerZoneCounts items={personalInventory} />
        <p>Your Inbox and account settings also go.</p>
      </>
    ),
  },
  {
    id: "rowanfield",
    label: "Rowanfield",
    content: (
      <>
        <p className={styles.agents}>
          {harbor && <AgentMark name={harbor.name} tone="tint-3" />}
          and
          {tide && <AgentMark name={tide.name} tone="tint-1" />}
          are disconnected
        </p>
        <p>
          {count(4, "task", "tasks")} they started are canceled ·{" "}
          {count(8, "request", "requests")} withdrawn ·{" "}
          {count(rowanfieldTokens, "token stops", "tokens stop")} working
        </p>
      </>
    ),
  },
  {
    id: "pinecrest",
    label: pinecrest,
    content: "You leave it. Nothing of yours works there.",
  },
  {
    id: "stays",
    label: "Stays",
    content: "What you made in Rowanfield and Pinecrest, as a former member's",
  },
];

type Scope = "space" | "rowanfield" | "account" | "account-deletion" | "worst";
type OpenDialog = "archive" | "export" | "delete";

function QuietZone({
  scope,
  openDialog,
  initiallyArchived = false,
}: {
  scope: Scope;
  openDialog?: OpenDialog;
  initiallyArchived?: boolean;
}) {
  const [archived, setArchived] = useState(initiallyArchived);
  const [deleted, setDeleted] = useState(false);
  const [configurationHelp, setConfigurationHelp] = useState(false);
  const [toaster] = useState(() => createToaster());
  const result = useRef<HTMLDivElement>(null);
  const archiveRow = useRef<HTMLDivElement>(null);
  const account = scope === "account" || scope === "account-deletion";
  const target = scope === "worst" ? worst : vendorPayments;
  const notify = (title: string) => toaster.success(title);
  const exportStarted = () =>
    notify("Export started. Follow its progress in Export my spaces.");
  const spacesExport = () => notify("Opens Export my spaces.");
  const deleteTrigger = <Button>Delete…</Button>;
  const remove = async () => {
    await pause(900);
    setDeleted(true);
  };

  useLayoutEffect(() => {
    if (archived && !initiallyArchived)
      archiveRow.current?.focus({ preventScroll: true });
  }, [archived, initiallyArchived]);
  useLayoutEffect(() => {
    if (deleted) result.current?.focus({ preventScroll: true });
  }, [deleted]);

  return (
    <div className={styles.pane}>
      <header className={styles.paneHeader}>
        <Breadcrumb
          ancestors={[]}
          prefix={
            account
              ? "Settings"
              : `${scope === "rowanfield" ? world.org.name : target.name} settings`
          }
          current={
            account
              ? "Profile"
              : scope === "rowanfield"
                ? "Members"
                : "Danger zone"
          }
        />
      </header>
      <div className={styles.paneBody}>
        <DangerZone title="Danger zone">
          {deleted ? (
            <div ref={result} tabIndex={-1} role="status">
              <SettingsRow
                empty
                value={
                  account
                    ? "Your account is deleted. You're signed out."
                    : `${target.name} is deleted.`
                }
              />
            </div>
          ) : account ? (
            <>
              <SettingsRow
                label="Export my spaces"
                value="Knowledge, goals, tasks and files"
                action={
                  <ExportDialog
                    trigger={<Button>Export…</Button>}
                    onDone={exportStarted}
                    defaultOpen={openDialog === "export"}
                  />
                }
              />
              {scope === "account" ? (
                <SettingsRow
                  label="Delete your account"
                  value={
                    <DangerZoneBlocked>
                      The server's configuration names you an admin of
                      Rowanfield.{" "}
                      <Link
                        className={styles.textButton}
                        render={
                          <button
                            type="button"
                            onClick={() => {
                              setConfigurationHelp(true);
                            }}
                          />
                        }
                      >
                        Change the server's configuration first ›
                      </Link>
                      <span role="status">
                        {configurationHelp && (
                          <>
                            {" "}
                            Ask someone with access to the server's
                            configuration to remove your admin entry there, then
                            return to Profile.
                          </>
                        )}
                      </span>
                    </DangerZoneBlocked>
                  }
                />
              ) : (
                <SettingsRow
                  label="Delete your account"
                  value={`Deletes your account and ${me.personal}'s spaces now. No undo.`}
                  action={
                    <DangerZoneTypedConfirmation
                      targetId={me.email}
                      confirmationText={me.email}
                      title="Delete your account for good?"
                      description="This happens now and cannot be undone."
                      confirmLabel="Delete my account"
                      cancelLabel="Keep my account"
                      pendingLabel="Deleting"
                      trigger={deleteTrigger}
                      defaultOpen={openDialog === "delete"}
                      onConfirm={remove}
                      secondaryAction={
                        <Link
                          className={styles.textButton}
                          render={
                            <button type="button" onClick={spacesExport} />
                          }
                        >
                          Export my spaces first ›
                        </Link>
                      }
                    >
                      <DangerZoneConsequences rows={accountConsequences} />
                    </DangerZoneTypedConfirmation>
                  }
                />
              )}
            </>
          ) : scope === "rowanfield" ? (
            <SettingsRow
              label={`Leave ${world.org.name}`}
              value={<DangerZoneBlocked>{adminLock}</DangerZoneBlocked>}
            />
          ) : (
            <>
              <div ref={archiveRow} tabIndex={-1}>
                <SettingsRow
                  label="Archive"
                  value={
                    archived
                      ? "This space is archived."
                      : "Stops agents and tasks in this space."
                  }
                  action={
                    archived ? undefined : (
                      <DangerZoneConfirmation
                        targetId={target.slug}
                        trigger={<Button>Archive…</Button>}
                        title={`Archive ${target.name}?`}
                        description="The space becomes read-only. Running tasks stop and agents can no longer work here."
                        confirmLabel="Archive the space"
                        cancelLabel="Keep the space open"
                        pendingLabel="Archiving"
                        defaultOpen={openDialog === "archive"}
                        onConfirm={async () => {
                          await pause(600);
                          setArchived(true);
                        }}
                      />
                    )
                  }
                />
              </div>
              <SettingsRow
                label={`Delete ${target.name}`}
                value="Deletes its goals, tasks, entries and files now. No undo."
                {...(archived
                  ? {
                      action: (
                        <DeleteSpace
                          target={target}
                          trigger={deleteTrigger}
                          onConfirm={remove}
                          defaultOpen={openDialog === "delete"}
                        />
                      ),
                    }
                  : { reason: "Archive this space before deleting it." })}
              />
            </>
          )}
        </DangerZone>
      </div>
      <ToastRegion toaster={toaster} />
    </div>
  );
}

function DeleteSpace({
  target,
  trigger,
  onConfirm,
  defaultOpen,
}: {
  target: typeof vendorPayments;
  trigger: React.ReactElement<Record<string, unknown>>;
  onConfirm: () => Promise<void>;
  defaultOpen?: boolean;
}) {
  return (
    <DangerZoneTypedConfirmation
      targetId={target.slug}
      confirmationText={target.slug}
      title={`Delete ${target.name} for good?`}
      description="This happens now and cannot be undone."
      confirmLabel={`Delete ${target.name} and its data`}
      cancelLabel={`Keep ${target.name}`}
      pendingLabel="Deleting"
      trigger={trigger}
      onConfirm={onConfirm}
      defaultOpen={defaultOpen}
    >
      <DangerZoneConsequences
        rows={[
          { id: "goes", label: "Goes", content: <Counts target={target} /> },
        ]}
      />
    </DangerZoneTypedConfirmation>
  );
}

const scopes = [
  { id: "space", label: "Vendor payments" },
  { id: "rowanfield", label: "Rowanfield, configured admin" },
  { id: "account", label: "Your account, configured admin" },
  { id: "account-deletion", label: "Your account" },
  { id: "worst", label: "Worst case" },
] as const;

function ScopeSwitcher() {
  const [scope, setScope] = useState<Scope>("space");
  return (
    <div className={styles.stage}>
      <div role="group" aria-label="State" className={styles.scopeSwitcher}>
        <span className={styles.scopeLabel} aria-hidden="true">
          State
        </span>
        {scopes.map(({ id, label }) => (
          <Button
            variant="secondary"
            className={styles.scopeButton}
            size="sm"
            key={id}
            aria-pressed={scope === id}
            onClick={() => {
              setScope(id);
            }}
          >
            {label}
          </Button>
        ))}
      </div>
      <QuietZone key={scope} scope={scope} />
    </div>
  );
}

export const QuietRows: Story = { render: () => <ScopeSwitcher /> };
export const ConfiguredAdminLock: Story = {
  render: () => <QuietZone scope="account" />,
};
export const Account: Story = {
  render: () => <QuietZone scope="account-deletion" />,
};
export const WorstCase: Story = {
  render: () => <QuietZone scope="worst" initiallyArchived />,
};
export const Archive: Story = {
  render: () => <QuietZone scope="space" openDialog="archive" />,
};
export const Export: Story = {
  render: () => <QuietZone scope="account-deletion" openDialog="export" />,
};
export const Delete: Story = {
  render: () => (
    <QuietZone scope="space" openDialog="delete" initiallyArchived />
  ),
};
export const DeleteCaseMismatch: Story = {
  ...Delete,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await userEvent.type(
      within(dialog).getByRole("textbox"),
      "VENDOR-PAYMENTS",
    );
  },
};
export const DeleteMatching: Story = {
  ...Delete,
  play: async ({ canvasElement, userEvent }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole(
      "alertdialog",
    );
    await userEvent.type(
      within(dialog).getByRole("textbox"),
      " vendor-payments ",
    );
  },
};
export const DeleteAccount: Story = {
  render: () => <QuietZone scope="account-deletion" openDialog="delete" />,
};
export const DeleteWorstCase: Story = {
  render: () => (
    <QuietZone scope="worst" openDialog="delete" initiallyArchived />
  ),
};

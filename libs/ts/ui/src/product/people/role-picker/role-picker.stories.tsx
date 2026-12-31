import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Users } from "lucide-react";
import { expect, waitFor, within } from "storybook/test";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { roleCapExample } from "../../story-data/registry";
import { member, world } from "../../story-data/world";
import {
  InvitePeopleForm,
  RolePicker,
  RolePickerFullScreen,
  RolePickerSheet,
  coreRoles,
  roleChangeMessage,
  roleLabel,
  type MemberRoleOption,
  type RolePickerPerson,
} from ".";
import styles from "./role-picker-stories.module.css";

const meta = {
  title: "Product/People/RolePicker",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const organization = world.org.name;
const memberCount = world.totals.members;
function pickerPerson({
  id,
  name,
  role,
}: {
  id: string;
  name: string;
  role: string;
}) {
  return { id, name, current: role.toLowerCase() };
}
function castPerson(id: string) {
  const record = member(id);
  if (!record)
    throw new Error(
      "Role choices require an organization membership in the sample cast",
    );
  return pickerPerson(record);
}
const people = {
  jordan: { ...castPerson("jordan"), self: true },
  alex: castPerson("alex"),
  dana: castPerson("dana"),
  miles: castPerson("miles"),
  priya: castPerson("priya"),
  worst: pickerPerson(world.worstCase.long),
} satisfies Record<string, Omit<RolePickerPerson, "organization">>;

const serverRoles = [...coreRoles, roleCapExample.option];
const impactFor = (role: string) =>
  role === roleCapExample.option.id
    ? { ...roleCapExample.impact, passesKey: "lark-and-moss-work-to-ana" }
    : undefined;

function Face({ name }: { name: string }) {
  return (
    <Avatar aria-hidden="true">
      <AvatarFallback>{name.charAt(0)}</AvatarFallback>
    </Avatar>
  );
}

type Toaster = ReturnType<typeof createToaster<ReactNode>>;

function Feedback({
  toaster,
  phone = false,
}: {
  toaster: Toaster;
  phone?: boolean;
}) {
  return (
    <ToastRegion toaster={toaster} variant={phone ? "phone" : undefined}>
      {() => (
        <Toast>
          <ToastTitle />
          <ToastAction />
          <ToastClose aria-label="Dismiss" />
        </Toast>
      )}
    </ToastRegion>
  );
}

function useMemberExample(
  initialRole: string,
  roles: readonly MemberRoleOption[] = coreRoles,
) {
  const [current, setCurrent] = useState(initialRole);
  const [toaster] = useState(() => createToaster());
  const scope = useRef<HTMLDivElement>(null);

  function changeRole(person: RolePickerPerson, next: string) {
    const option = roles.find(({ id }) => id === next);
    if (!option) return;
    setCurrent(next);
    toaster.success(roleChangeMessage(person, option), {
      action: {
        label: "Undo",
        onAction: () => {
          setCurrent(person.current);
          requestAnimationFrame(() => {
            scope.current
              ?.querySelector<HTMLElement>(
                ':is([role="radio"], [role="menuitemradio"])[aria-checked="true"]',
              )
              ?.focus({ preventScroll: true });
          });
        },
      },
    });
  }

  return { current, toaster, scope, changeRole };
}

function MenuExample({
  subject = people.miles,
  serverRole = false,
  lockedReason,
}: {
  subject?: (typeof people)[keyof typeof people];
  serverRole?: boolean;
  lockedReason?: string;
}) {
  const roles = serverRole ? serverRoles : coreRoles;
  const { current, toaster, scope, changeRole } = useMemberExample(
    subject.current,
    roles,
  );
  const person = { ...subject, organization, current };
  const [open, setOpen] = useState(true);
  const trayId = useId();

  return (
    <div ref={scope} className={styles.stage} data-open={open || undefined}>
      <Tray id={trayId}>
        <TrayHeader icon={Users} heading={<h2>Members · {memberCount}</h2>} />
        <Card size="tight">
          <div className={styles.member}>
            <Face name={person.name} />
            <div className={styles.who}>
              <span className={styles.name}>
                {person.name}
                {"self" in person && <span> · you</span>}
              </span>
            </div>
            <RolePicker
              person={person}
              menuAnchor={`[id="${trayId}"]`}
              roles={roles}
              lockedReason={lockedReason}
              impactFor={serverRole ? impactFor : undefined}
              open={open}
              onOpenChange={setOpen}
              onRoleChange={(next) => {
                changeRole(person, next);
              }}
            />
          </div>
        </Card>
      </Tray>
      <Feedback toaster={toaster} />
    </div>
  );
}

export const CoreRoles: Story = { render: () => <MenuExample /> };
export const ServerRole: Story = {
  render: () => <MenuExample subject={people.priya} serverRole />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(
      await canvas.findByRole("menuitemradio", { name: /^Viewer\b/u }),
    );
  },
};
export const LockedRole: Story = {
  render: () => (
    <MenuExample
      subject={people.jordan}
      lockedReason="Set in the server's configuration."
    />
  ),
};
export const WorstCase: Story = {
  render: () => <MenuExample subject={people.worst} />,
};

function InviteExample({
  initial = "jo@rowanfield.example",
  sending: initiallySending = false,
  phone = false,
}: {
  initial?: string;
  sending?: boolean;
  phone?: boolean;
}) {
  const [emails, setEmails] = useState(initial);
  const [role, setRole] = useState("member");
  const [sending, setSending] = useState(initiallySending);
  const [toaster] = useState(() => createToaster());
  const form = useRef<HTMLDivElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);

  useEffect(
    () => () => {
      clearTimeout(timer.current);
    },
    [],
  );

  function reset() {
    clearTimeout(timer.current);
    setSending(false);
    setEmails("jo@rowanfield.example");
    setRole("member");
    form.current?.querySelector("input")?.focus({ preventScroll: true });
  }

  return (
    <div className={styles.inviteStage}>
      <div className={styles.inviteSurface} ref={form}>
        <InvitePeopleForm
          organization={organization}
          mode={phone ? "invite" : "add"}
          variant={phone ? "phone" : "desktop"}
          emails={emails}
          onEmailsChange={setEmails}
          roles={coreRoles}
          role={role}
          onRoleChange={setRole}
          sending={sending}
          onCancel={reset}
          onSend={({ emails }) => {
            setSending(true);
            timer.current = setTimeout(() => {
              reset();
              toaster.success(
                emails.length === 1
                  ? `Added ${emails[0] ?? ""}`
                  : `Added ${String(emails.length)} people`,
              );
            }, 700);
          }}
        />
      </div>
      <Feedback toaster={toaster} />
    </div>
  );
}

export const InviteForm: Story = { render: () => <InviteExample /> };
export const InviteEmpty: Story = {
  render: () => <InviteExample initial="" />,
};
export const InviteMultiple: Story = {
  render: () => (
    <InviteExample initial="jo@rowanfield.example, zoe@rowanfield.example, sri@rowanfield.example" />
  ),
};
export const InviteSending: Story = { render: () => <InviteExample sending /> };
export const InviteOnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => <InviteExample initial="" phone />,
  play: async ({ canvas, userEvent }) => {
    const emails = canvas.getByRole("textbox", { name: "Emails" });
    await userEvent.click(emails);
    await userEvent.paste(
      "jo@rowanfield.example; JO@rowanfield.example; wrong",
    );
    await userEvent.keyboard("{Enter}");
    const send = canvas.getByRole("button", { name: "Send 1 invitation" });
    await expect(send).toHaveAttribute("aria-disabled", "true");
    await expect(canvas.getByText("One address isn't right.")).toBeVisible();
    await expect(canvas.getByText("Invalid email address")).toBeInTheDocument();
    const invalid = canvas.getByText("wrong", { selector: "bdi" });
    const remove = invalid.parentElement?.querySelector(
      '[data-slot="token-input-token-remove"]',
    );
    if (!remove)
      throw new Error("Missing remove control on the marked address");
    await userEvent.click(remove);
    await expect(canvas.queryByText("Invalid email address")).toBeNull();
    await expect(send).toBeEnabled();
  },
};

function PhoneExample({ serverRole = false }: { serverRole?: boolean }) {
  const roles = serverRole ? serverRoles : coreRoles;
  const { current, toaster, scope, changeRole } = useMemberExample(
    "member",
    roles,
  );
  const [open, setOpen] = useState(true);
  const person = { ...people.dana, current, organization };
  return (
    <div className={styles.phoneShell}>
      <PhoneStoryShell tab="Me" inbox={1}>
        <div ref={scope} className={styles.phone}>
          <h1>{organization} settings</h1>
          <Tray>
            <TrayHeader
              icon={Users}
              heading={<h2>Members · {memberCount}</h2>}
            />
            <Card size="tight">
              <ul className={styles.phonePeople}>
                {[people.jordan, people.alex, people.dana, people.priya].map(
                  (entry) => (
                    <li key={entry.name}>
                      <Face name={entry.name} />
                      <span>{entry.name}</span>
                      {entry !== people.dana && (
                        <small>{roleLabel(roles, entry.current)}</small>
                      )}
                      {entry === people.dana && (
                        <RolePickerSheet
                          open={open}
                          onOpenChange={setOpen}
                          trigger={
                            <Button
                              variant="ghost"
                              aria-label={`Role for ${entry.name}: ${roleLabel(roles, current)}`}
                            >
                              {roleLabel(roles, current)}
                            </Button>
                          }
                          person={person}
                          roles={roles}
                          impactFor={serverRole ? impactFor : undefined}
                          onRoleChange={(next) => {
                            changeRole(person, next);
                          }}
                        />
                      )}
                    </li>
                  ),
                )}
              </ul>
            </Card>
          </Tray>
          <Feedback toaster={toaster} phone />
        </div>
      </PhoneStoryShell>
    </div>
  );
}

function FullScreenExample() {
  const [current, setCurrent] = useState("member");
  const [open, setOpen] = useState(true);
  const person = { ...people.dana, current, organization };
  return (
    <div className={styles.phoneShell}>
      <PhoneStoryShell tab="Me" inbox={1}>
        <RolePickerFullScreen
          open={open}
          onOpenChange={setOpen}
          person={person}
          roles={coreRoles}
          onRoleChange={setCurrent}
        />
      </PhoneStoryShell>
    </div>
  );
}

export const FullScreenOnAPhone: Story = {
  name: "Full screen on a phone",
  render: () => <FullScreenExample />,
  globals: { viewport: { value: "phone" } },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog");
    await waitFor(async () => {
      await expect(dialog).toBeVisible();
    });
    const inside = within(dialog);
    await expect(
      inside.getByRole("radio", { name: /^Member\b/u }),
    ).toHaveAttribute("aria-checked", "true");
    await expect(
      inside.getByRole("button", { name: "Choose a new role" }),
    ).toBeDisabled();
  },
};

export const FullScreenNewRoleChosenOnAPhone: Story = {
  name: "Full screen, a new role chosen",
  ...FullScreenOnAPhone,
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const dialog = await page.findByRole("dialog");
    const inside = within(dialog);
    await userEvent.click(
      await inside.findByRole("radio", { name: /^Admin\b/u }),
    );
    await expect(
      inside.getByRole("button", { name: "Make \u2068Dana\u2069 an admin" }),
    ).toBeEnabled();
  },
};

export const OnPhone: Story = {
  render: () => <PhoneExample />,
  globals: { viewport: { value: "phone" } },
};

export const ServerRoleOnPhone: Story = {
  ...OnPhone,
  render: () => <PhoneExample serverRole />,
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole("radio", { name: "Viewer" }));
  },
};

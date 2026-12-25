import { useLocale } from "#translator";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { formats } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { Check, CircleAlert } from "lucide-react";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogBody,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@lorebay/ui/dialog";
import { Field, FieldLabel, FieldError } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { SettingsRow } from "@lorebay/ui/settings-row";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Switch, SwitchThumb } from "@lorebay/ui/switch";
import { StateChip } from "@lorebay/ui/state-chip";
import { SettingsTray } from "@lorebay/ui/tray";
import { createToaster, ToastRegion } from "@lorebay/ui/toast";
import { useEffect, useRef, useState } from "react";
import styles from "./settings-sections.module.css";

export type ExampleSection =
  "working-hours" | "calendars" | "language" | "directory";

function EditableRow({
  label,
  initial,
  hint,
  fields,
  saved,
  notify,
  onOpen,
}: {
  label: string;
  initial: string;
  hint?: string;
  fields?: readonly string[];
  saved?: string;
  notify: (message: string) => void;
  onOpen: () => void;
}) {
  const locale = useLocale();
  const [value, setValue] = useState(initial);
  const [open, setOpen] = useState(false);
  const names = fields ?? [label];
  const shown = fields
    ? value
        .split(" to ")
        .map((part) => formats(locale).clockTime(part))
        .join(" to ")
    : value;
  return (
    <SettingsRow
      label={label}
      value={shown}
      hint={hint}
      action={
        <Dialog
          open={open}
          onOpenChange={(next) => {
            if (next) onOpen();
            setOpen(next);
          }}
        >
          <DialogTrigger
            render={
              <Button
                className={styles.rowAction}
                variant="ghost"
                aria-label={`Change ${label.toLowerCase()}`}
              />
            }
          >
            Change
          </DialogTrigger>
          <DialogBackdrop />
          <DialogContent
            layout="form"
            render={
              <form
                onSubmit={(event) => {
                  event.preventDefault();
                  const form = new FormData(event.currentTarget);
                  setValue(
                    names
                      .map((name) => {
                        const field = form.get(name);
                        return typeof field === "string" ? field : "";
                      })
                      .join(" to "),
                  );
                  setOpen(false);
                  notify(saved ?? `${label} saved`);
                }}
              />
            }
          >
            <DialogHeader>
              <DialogTitle>Change {label.toLowerCase()}</DialogTitle>
            </DialogHeader>
            <DialogBody>
              {names.map((name, index) => (
                <Field key={name}>
                  <FieldLabel>{name}</FieldLabel>
                  <Input
                    name={name}
                    type={fields ? "time" : "text"}
                    defaultValue={fields ? value.split(" to ")[index] : value}
                    required
                  />
                  <FieldError />
                </Field>
              ))}
            </DialogBody>
            <DialogFooter>
              <DialogClose render={<Button />}>Cancel</DialogClose>
              <Button type="submit" variant="primary">
                Save
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      }
    />
  );
}

export function SettingsSectionExample({
  section,
  empty = false,
  personal = false,
  namespaceName = "Rowanfield",
}: {
  section: ExampleSection;
  empty?: boolean;
  personal?: boolean;
  namespaceName?: string;
}) {
  const [toast] = useState(() => createToaster());
  const [away, setAway] = useState(true);
  const [saveState, setSaveState] = useState<"saving" | "saved">("saved");
  const [firstDay, setFirstDay] = useState<string | null>("Monday");
  useEffect(
    () => () => {
      toast.dismiss();
    },
    [toast],
  );
  const notify = (message: string) => {
    toast(message, { type: "success" });
  };
  const saved = () => {
    setSaveState("saving");
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        setSaveState("saved");
      });
    });
  };
  const [calendars, setCalendars] = useState(() =>
    empty
      ? []
      : [
          {
            id: 0,
            name: "Team calendar",
            owner: "Elena Ortiz",
            connected: true,
          },
          {
            id: 1,
            name: "Release dates",
            owner: "Jordan Ellis",
            connected: false,
          },
        ],
  );
  const [adding, setAdding] = useState(false);
  const [reconnecting, setReconnecting] = useState<number>();
  const [reconnected, setReconnected] = useState<number>();
  const nextId = useRef(2);
  const addTrigger = useRef<HTMLButtonElement>(null);
  const reconnectFocus = useRef<number | undefined>(undefined);
  const removeTriggers = useRef(new Map<number, HTMLButtonElement>());
  const addCalendar = (
    <Dialog
      open={adding}
      onOpenChange={(open) => {
        if (open) toast.dismiss();
        setAdding(open);
      }}
    >
      <DialogTrigger render={<Button ref={addTrigger} />}>
        Add calendar
      </DialogTrigger>
      <DialogBackdrop />
      <DialogContent
        layout="form"
        finalFocus={() => addTrigger.current}
        render={
          <form
            onSubmit={(event) => {
              event.preventDefault();
              const field = new FormData(event.currentTarget).get("name");
              const name = typeof field === "string" ? field.trim() : "";
              if (!name) return;
              const id = nextId.current++;
              setCalendars((items) => [
                ...items,
                {
                  id,
                  name,
                  owner: "Elena Ortiz",
                  connected: true,
                },
              ]);
              setAdding(false);
              notify("Calendar added");
            }}
          />
        }
      >
        <DialogHeader>
          <DialogTitle>Add calendar</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <Field>
            <FieldLabel>Calendar name</FieldLabel>
            <Input name="name" required pattern=".*\S.*" />
            <FieldError />
          </Field>
        </DialogBody>
        <DialogFooter>
          <DialogClose render={<Button />}>Cancel</DialogClose>
          <Button type="submit" variant="primary">
            Add calendar
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
  return (
    <>
      {section === "working-hours" ? (
        <SettingsTray
          heading="Working hours"
          description="When people see you as available."
        >
          <EditableRow
            label="Days"
            initial="Monday to Friday"
            notify={notify}
            onOpen={() => {
              toast.dismiss();
            }}
          />
          <EditableRow
            label="Hours"
            initial="09:00 to 17:30"
            hint="Your time zone, Europe/Lisbon"
            fields={["Start", "End"]}
            saved="Working hours saved"
            notify={notify}
            onOpen={() => {
              toast.dismiss();
            }}
          />
          <SettingsRow
            label="Show me as away outside these hours"
            value=""
            saveState={saveState}
            action={
              <Switch
                aria-label="Show me as away outside these hours"
                checked={away}
                onCheckedChange={(value) => {
                  setAway(value);
                  saved();
                }}
              >
                <SwitchThumb />
              </Switch>
            }
          />
        </SettingsTray>
      ) : section === "calendars" ? (
        <SettingsTray
          heading="Calendars"
          description={
            personal
              ? "Calendars you can see."
              : `Calendars everyone in ${namespaceName} can see.`
          }
          actions={calendars.length ? addCalendar : undefined}
        >
          {calendars.length === 0 ? (
            <SettingsRow empty value="No calendars yet" action={addCalendar} />
          ) : (
            calendars.map((calendar) => (
              <SettingsRow
                key={calendar.id}
                label={calendar.name}
                hint={`Shared by ${calendar.owner}`}
                value={
                  <StateChip
                    tone={calendar.connected ? "on" : "risk"}
                    leading={
                      <Icon icon={calendar.connected ? Check : CircleAlert} />
                    }
                  >
                    {calendar.connected ? "Connected" : "Needs access again"}
                  </StateChip>
                }
                saveState={
                  reconnecting === calendar.id
                    ? "saving"
                    : reconnected === calendar.id
                      ? "saved"
                      : undefined
                }
                action={
                  calendar.connected ? (
                    <ConfirmDialog
                      title={`Remove ${calendar.name}?`}
                      onOpenChange={(open) => {
                        if (open) toast.dismiss();
                      }}
                      cancelLabel="Cancel"
                      confirmLabel="Remove calendar"
                      tone="danger"
                      trigger={
                        <Button
                          className={styles.rowAction}
                          variant="ghost"
                          aria-label={`Remove ${calendar.name}`}
                          ref={(node) => {
                            if (node) {
                              removeTriggers.current.set(calendar.id, node);
                              if (reconnectFocus.current === calendar.id) {
                                node.focus();
                                reconnectFocus.current = undefined;
                              }
                            } else removeTriggers.current.delete(calendar.id);
                          }}
                        >
                          Remove
                        </Button>
                      }
                      finalFocus={() =>
                        removeTriggers.current.get(calendar.id) ??
                        addTrigger.current
                      }
                      onConfirm={() => {
                        setCalendars((items) =>
                          items.filter((item) => item.id !== calendar.id),
                        );
                        notify("Calendar removed");
                      }}
                    />
                  ) : (
                    <Button
                      className={styles.rowAction}
                      variant="ghost"
                      disabled={reconnecting === calendar.id}
                      onClick={(event) => {
                        if (document.activeElement === event.currentTarget)
                          reconnectFocus.current = calendar.id;
                        setReconnecting(calendar.id);
                        requestAnimationFrame(() => {
                          requestAnimationFrame(() => {
                            setCalendars((items) =>
                              items.map((item) =>
                                item.id === calendar.id
                                  ? { ...item, connected: true }
                                  : item,
                              ),
                            );
                            setReconnecting(undefined);
                            setReconnected(calendar.id);
                          });
                        });
                      }}
                    >
                      Reconnect
                    </Button>
                  )
                }
              />
            ))
          )}
        </SettingsTray>
      ) : section === "language" ? (
        <SettingsTray heading="Language and region">
          <EditableRow
            label="Language"
            initial="English (United States)"
            notify={notify}
            onOpen={() => {
              toast.dismiss();
            }}
          />
          <EditableRow
            label="Date format"
            initial="16 Dec 2026"
            notify={notify}
            onOpen={() => {
              toast.dismiss();
            }}
          />
          <SettingsRow
            label="First day of the week"
            saveState={saveState}
            value={
              <Select
                value={firstDay}
                onValueChange={(value) => {
                  setFirstDay(value);
                  saved();
                }}
              >
                <SelectTrigger aria-label="First day of the week">
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {[
                    "Monday",
                    "Tuesday",
                    "Wednesday",
                    "Thursday",
                    "Friday",
                    "Saturday",
                    "Sunday",
                  ].map((day) => (
                    <SelectItem key={day} value={day}>
                      {day}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            }
          />
        </SettingsTray>
      ) : (
        <SettingsTray heading="People">
          <SettingsRow variant="membership" label="Elena Ortiz" value="Owner" />
          <SettingsRow
            variant="membership"
            label="Jordan Ellis"
            value="Member"
          />
          <SettingsRow variant="membership" label="Alex Novak" value="Member" />
        </SettingsTray>
      )}
      <ToastRegion toaster={toast} />
    </>
  );
}

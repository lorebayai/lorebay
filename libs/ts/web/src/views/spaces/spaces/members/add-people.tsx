"use client";

import { foldLetters } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { Field, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Face, Modal } from "@lorebay/ui/space-list";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useCallback,
  useId,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";
import { filled, type AddPeopleForm } from "../../../../slots";
import { AddPeopleHostContext } from "./add-people-form";
import {
  roleDescriptions,
  withinCap,
  type AddPersonCandidate,
  type RosterPerson,
  type SpaceRole,
} from "./members-model";
import css from "./members-view.module.css";

/** A host's step for someone outside the organization. */
export type AddPeopleFill = ReactNode | ((form: AddPeopleForm) => ReactNode);

const firstName = (name: string) => name.split(" ")[0] ?? name;

function FormSelect({
  label,
  context,
  value,
  options,
  onChange,
  phone,
  placeholder,
}: {
  label: string;
  context?: string;
  value: string;
  options: readonly {
    value: string;
    label: string;
    person?: boolean;
    description?: string;
  }[];
  onChange: (value: string) => void;
  phone: boolean;
  placeholder?: string;
}) {
  return (
    <Select
      value={value || null}
      presentation={phone ? "sheet" : "popover"}
      onValueChange={(next) => {
        if (typeof next === "string") onChange(next);
      }}
    >
      <SelectLabel>
        {label}
        {context && <VisuallyHidden> {context}</VisuallyHidden>}
      </SelectLabel>
      <SelectTrigger className={css.formSelect}>
        <SelectValue>
          {options.find((option) => option.value === value)?.label ??
            placeholder}
        </SelectValue>
      </SelectTrigger>
      <SelectContent sheetTitle={label}>
        <SelectList>
          {options.map((option) => (
            <SelectItem
              key={option.value}
              value={option.value}
              label={option.label}
              aria-label={
                option.description
                  ? `${option.label} ${option.description}`
                  : undefined
              }
              description={
                option.description ? ` ${option.description}` : undefined
              }
            >
              {option.person ? (
                <span className={css.identity}>
                  <span aria-hidden="true">
                    <Face name={option.label} />
                  </span>
                  {option.label}
                </span>
              ) : (
                option.label
              )}
            </SelectItem>
          ))}
        </SelectList>
      </SelectContent>
    </Select>
  );
}

export function AddPeople({
  phone,
  current,
  candidates,
  initialName,
  initialId,
  searchLabel,
  availableRoles,
  defaultRole = "Contributor",
  space,
  spaceId,
  addPeopleOutside,
  org,
  onClose,
  onAdd,
}: {
  phone: boolean;
  current: readonly RosterPerson[];
  candidates: readonly AddPersonCandidate[];
  initialName?: string;
  initialId?: string;
  searchLabel?: string;
  availableRoles: readonly SpaceRole[];
  defaultRole?: SpaceRole;
  space: string;
  spaceId: string;
  addPeopleOutside?: AddPeopleFill;
  org: string;
  onClose: () => void;
  onAdd: (person: AddPersonCandidate, role?: SpaceRole) => void;
}) {
  const form = useId();
  const [name, setName] = useState(initialName ?? "");
  const [id, setId] = useState(initialId ?? "");
  const [role, setRole] = useState<SpaceRole>();
  const [actionSlot, setActionSlot] = useState<HTMLElement | null>(null);
  const [actionsTaken, setActionsTaken] = useState(0);
  const takeAction = useCallback(() => {
    setActionsTaken((count) => count + 1);
    return () => {
      setActionsTaken((count) => count - 1);
    };
  }, []);
  const normalized = foldLetters(name).trim();
  const matched = candidates.filter(
    (person) =>
      normalized &&
      (foldLetters(person.name).includes(normalized) ||
        foldLetters(person.email) === normalized),
  );
  const selected =
    candidates.find((person) => person.id === id) ??
    (matched.length === 1 ? matched[0] : undefined);
  const already =
    selected && current.some((person) => person.id === selected.id);
  const cap = selected?.cap;
  const available = cap
    ? availableRoles.filter((role) => withinCap(role, cap.role))
    : availableRoles;
  const effectiveRole =
    available.find((option) => option === (role ?? defaultRole)) ??
    available[0];
  const roleLabel = `Role in ${space}`;
  const outside = normalized && matched.length === 0 && !selected;
  const hasFill =
    typeof addPeopleOutside === "function" || filled(addPeopleOutside);
  const canAdd = Boolean(selected && !already && effectiveRole);

  const hostForm: AddPeopleForm = {
    text: name.trim(),
    space: spaceId,
    spaceRole: effectiveRole ?? defaultRole,
    availableRoles,
    phone,
    pick: setId,
    close: onClose,
  };
  const fill =
    typeof addPeopleOutside === "function"
      ? outside && addPeopleOutside(hostForm)
      : addPeopleOutside;

  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!selected || already || !effectiveRole) return;
    onAdd(selected, effectiveRole);
    onClose();
  }

  return (
    <Modal
      title={`Add people to ${space}`}
      phone={phone}
      onClose={onClose}
      scrollBody
      action={
        <>
          <Button
            variant="ghost"
            size={phone ? "touch" : "lg"}
            onClick={onClose}
          >
            Cancel
          </Button>
          {actionsTaken === 0 && (
            <Button
              variant="primary"
              size={phone ? "touch" : "lg"}
              type="submit"
              form={form}
              disabled={!canAdd}
            >
              Add
            </Button>
          )}
          <span ref={setActionSlot} className={css.actionSlot} />
        </>
      }
    >
      <form id={form} className={css.form} onSubmit={submit}>
        <Field>
          <FieldLabel>
            {hasFill ? "Name or email address" : "Find a person"}
          </FieldLabel>
          <Input
            type="search"
            value={name}
            onChange={(event) => {
              setName(event.target.value);
              setId("");
              setRole(undefined);
            }}
            placeholder={(!hasFill && searchLabel) || "Name or email address"}
          />
        </Field>
        {matched.length > 1 && (
          <FormSelect
            label="Person"
            value={id}
            onChange={(next) => {
              setId(next);
              setRole(undefined);
            }}
            phone={phone}
            placeholder="Choose a person"
            options={matched.map((person) => ({
              value: person.id,
              label: person.name,
              person: true,
            }))}
          />
        )}
        {selected && (
          <p className={css.identity}>
            <Face name={selected.name} />
            {selected.name}
          </p>
        )}
        {already && (
          <Notice>
            <bdi>{selected.name}</bdi> is already in this space.
          </Notice>
        )}
        {outside &&
          (filled(fill) ? (
            <AddPeopleHostContext.Provider
              value={{ form: hostForm, actionSlot, takeAction }}
            >
              {fill}
            </AddPeopleHostContext.Provider>
          ) : (
            <Notice>
              <bdi>{name.trim()}</bdi> is not in <bdi>{org}</bdi>.
            </Notice>
          ))}
        {!already && selected && effectiveRole && (
          <>
            {available.length === 1 ? (
              <FactList
                variant="columns"
                valueStyle="plain"
                facts={[{ label: roleLabel, value: effectiveRole }]}
              />
            ) : (
              <FormSelect
                label={roleLabel}
                value={effectiveRole}
                phone={phone}
                onChange={(next) => {
                  const selectedRole = available.find(
                    (option) => option === next,
                  );
                  if (selectedRole)
                    setRole(
                      selectedRole === defaultRole ? undefined : selectedRole,
                    );
                }}
                options={available.map((value) => ({
                  value,
                  label: value,
                  description: roleDescriptions[value],
                }))}
              />
            )}
            {cap && available.length < availableRoles.length && (
              <Notice>
                {cap.role === "Viewer" && cap.setBy === org ? (
                  <>
                    <bdi>{firstName(selected.name)}</bdi> is read-only in{" "}
                    <bdi>{org}</bdi>, so Viewer is the only role available.
                  </>
                ) : (
                  <>
                    {cap.role === "Viewer"
                      ? "Viewer is the only role available"
                      : `${cap.role} is the highest role available`}
                    , set by <bdi>{cap.setBy}</bdi>.
                  </>
                )}
              </Notice>
            )}
          </>
        )}
      </form>
    </Modal>
  );
}

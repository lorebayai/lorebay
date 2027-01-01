"use client";

import { useTranslations } from "#translator";
import { foldLetters } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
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
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";
import { filled, type AddPeopleForm } from "../../../../slots";
import { AddPeopleHostContext } from "./add-people-form";
import {
  roles,
  spaceRoleName,
  withinCap,
  type AddPersonCandidate,
  type RosterPerson,
  type SpaceRole,
} from "./members-model";
import css from "./members-view.module.css";

const roleDescriptionKeys = {
  Owner: "web.spaceManage.roleDescription.owner",
  Admin: "web.spaceManage.roleDescription.admin",
  Contributor: "web.spaceManage.roleDescription.contributor",
  Viewer: "web.spaceManage.roleDescription.viewer",
} as const satisfies Record<SpaceRole, string>;

export function spaceRoleDescription(t: Translate, role: SpaceRole) {
  return t(roleDescriptionKeys[role]);
}

/** A host's step for someone outside the organization. */
export type AddPeopleFill = ReactNode | ((form: AddPeopleForm) => ReactNode);

function PersonIdentity({ name, size }: { name: string; size?: "sm" | "md" }) {
  return (
    <span className={css.identity}>
      <span aria-hidden="true" className={css.personFace}>
        <Face name={name} size={size} />
      </span>
      <span className={css.personName}>{name}</span>
    </span>
  );
}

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
  const choice = options.find((option) => option.value === value);
  return (
    <Select
      value={value || null}
      presentation={phone ? "sheet" : "popover"}
      onValueChange={(next) => {
        if (typeof next === "string") onChange(next);
      }}
    >
      <Field>
        <SelectLabel>
          {label}
          {context && <VisuallyHidden> {context}</VisuallyHidden>}
        </SelectLabel>
        <SelectTrigger className={css.formSelect}>
          <SelectValue>
            {choice?.person ? (
              <PersonIdentity name={choice.label} size="sm" />
            ) : (
              (choice?.label ?? placeholder)
            )}
          </SelectValue>
        </SelectTrigger>
      </Field>
      <SelectContent size="lg" sheetTitle={label}>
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
                <PersonIdentity name={option.label} />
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
  name,
  initialId,
  searchLabel,
  availableRoles,
  defaultRole = "Contributor",
  space,
  spaceId,
  addPeopleOutside,
  org,
  readOnly,
  onNameChange,
  onClose,
  onAdd,
}: {
  phone: boolean;
  current: readonly RosterPerson[];
  candidates: readonly AddPersonCandidate[];
  name: string;
  initialId?: string;
  searchLabel?: string;
  availableRoles: readonly SpaceRole[];
  defaultRole?: SpaceRole;
  space: string;
  spaceId: string;
  addPeopleOutside?: AddPeopleFill;
  org: string;
  readOnly: boolean;
  onNameChange: (name: string) => void;
  onClose: () => void;
  onAdd: (person: AddPersonCandidate, role?: SpaceRole) => void;
}) {
  const t = useTranslations();
  const form = useId();
  const searchInput = useRef<HTMLInputElement>(null);
  const hadFill = useRef(false);
  const [{ revision, id, note, pickedByHost, role }, setPerson] = useState({
    revision: 0,
    id: initialId ?? "",
    note: undefined as string | undefined,
    pickedByHost: false,
    role: undefined as SpaceRole | undefined,
  });
  const [actionSlot, setActionSlot] = useState<HTMLElement | null>(null);
  const [actionsTaken, setActionsTaken] = useState(0);
  const takeAction = useCallback(() => {
    setActionsTaken((count) => count + 1);
    return () => {
      setActionsTaken((count) => count - 1);
    };
  }, []);
  const pick = useCallback<AddPeopleForm["pick"]>(
    (personId, note, pickedRole) => {
      const nextRole = roles.find((option) => option === pickedRole);
      setPerson((current) =>
        current.revision === revision
          ? {
              ...current,
              id: personId,
              note,
              pickedByHost: true,
              ...(nextRole ? { role: nextRole } : {}),
            }
          : current,
      );
    },
    [revision],
  );
  const normalized = foldLetters(name).trim();
  const matched = candidates.filter(
    (person) =>
      normalized &&
      (foldLetters(person.name).includes(normalized) ||
        foldLetters(person.email) === normalized),
  );
  const selected =
    candidates.find((person) => person.id === id) ??
    (!pickedByHost && matched.length === 1 ? matched[0] : undefined);
  const showsPersonPicker = matched.length > 1;
  const personChoices =
    showsPersonPicker && selected && !matched.includes(selected)
      ? [selected, ...matched]
      : matched;
  const already =
    selected && current.some((person) => person.id === selected.id);
  const cap = selected?.cap;
  const available = cap
    ? availableRoles.filter((role) => withinCap(role, cap.role))
    : availableRoles;
  const effectiveRole =
    available.find((option) => option === (role ?? defaultRole)) ??
    available[0];
  const roleLabel = t("web.spaceManage.addPeople.roleInSpace", {
    space: `\u2068${space}\u2069`,
  });
  const outside =
    !readOnly &&
    normalized !== "" &&
    !selected &&
    (pickedByHost || matched.length === 0);
  const hasFill =
    typeof addPeopleOutside === "function" || filled(addPeopleOutside);
  const canAdd = !readOnly && Boolean(selected && !already && effectiveRole);

  const hostForm: AddPeopleForm = {
    text: name.trim(),
    space: spaceId,
    spaceRole: effectiveRole ?? defaultRole,
    availableRoles,
    phone,
    pick,
    close: onClose,
  };
  const fill =
    typeof addPeopleOutside === "function"
      ? outside && addPeopleOutside(hostForm)
      : addPeopleOutside;
  const showFill = outside && filled(fill);
  useLayoutEffect(() => {
    const input = searchInput.current;
    if (
      hadFill.current &&
      selected &&
      input &&
      input.ownerDocument.activeElement === input.ownerDocument.body
    ) {
      input.focus();
    }
    hadFill.current = showFill;
  }, [selected, showFill]);

  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (readOnly || !selected || already || !effectiveRole) return;
    onAdd(selected, effectiveRole);
    onClose();
  }

  return (
    <Modal
      title={t("web.spaceManage.addPeople.title", {
        space: `\u2068${space}\u2069`,
      })}
      phone={phone}
      size="form"
      onClose={onClose}
      scrollBody
      hideClose
      action={
        <>
          <Button onClick={onClose}>
            {t("web.spaceManage.addPeople.cancel")}
          </Button>
          {actionsTaken === 0 && (
            <Button
              variant="primary"
              type="submit"
              form={form}
              disabled={!canAdd}
            >
              {t("web.spaceManage.addPeople.add")}
            </Button>
          )}
          <span
            ref={setActionSlot}
            className={css.actionSlot}
            data-dialog-submit={actionsTaken > 0 ? "" : undefined}
          />
        </>
      }
    >
      <form noValidate id={form} className={css.form} onSubmit={submit}>
        <Field>
          <FieldLabel>
            {hasFill
              ? t("web.spaceManage.addPeople.nameOrEmail")
              : t("web.spaceManage.addPeople.findPerson")}
          </FieldLabel>
          <Input
            dir="auto"
            ref={searchInput}
            type="search"
            value={name}
            readOnly={readOnly}
            onChange={(event) => {
              const nextName = event.target.value;
              onNameChange(nextName);
              setPerson((current) => ({
                revision:
                  current.revision + Number(nextName.trim() !== name.trim()),
                id: "",
                note: undefined,
                pickedByHost: false,
                role: undefined,
              }));
            }}
            placeholder={
              (!hasFill && searchLabel) ||
              t("web.spaceManage.addPeople.nameOrEmail")
            }
          />
        </Field>
        {showsPersonPicker && (
          <FormSelect
            label={t("web.spaceManage.addPeople.personLabel")}
            value={id}
            onChange={(next) => {
              setPerson((current) => ({
                ...current,
                id: next,
                note: undefined,
                pickedByHost: false,
                role: undefined,
              }));
            }}
            phone={phone}
            placeholder={t("web.spaceManage.addPeople.choosePerson")}
            options={personChoices.map((person) => ({
              value: person.id,
              label: person.name,
              person: true,
            }))}
          />
        )}
        {selected && !showsPersonPicker && (
          <p className={css.identity}>
            <Face name={selected.name} />
            {selected.name}
          </p>
        )}
        {already && (
          <Notice>
            {t.rich("web.spaceManage.addPeople.alreadyInSpace", {
              name: selected.name,
              bdi: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </Notice>
        )}
        {outside &&
          (showFill ? (
            <AddPeopleHostContext.Provider
              value={{ form: hostForm, actionSlot, takeAction }}
            >
              {fill}
            </AddPeopleHostContext.Provider>
          ) : matched.length === 0 ? (
            <Notice>
              {t.rich("web.spaceManage.addPeople.notInOrg", {
                name: name.trim(),
                org,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </Notice>
          ) : null)}
        {!already && selected && effectiveRole && (
          <>
            {available.length === 1 ? (
              <FactList
                variant="columns"
                valueStyle="plain"
                facts={[
                  {
                    label: roleLabel,
                    value: spaceRoleName(t, effectiveRole.toLowerCase()),
                  },
                ]}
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
                    setPerson((current) => ({
                      ...current,
                      role:
                        selectedRole === defaultRole ? undefined : selectedRole,
                    }));
                }}
                options={available.map((value) => ({
                  value,
                  label: spaceRoleName(t, value.toLowerCase()),
                  description: spaceRoleDescription(t, value),
                }))}
              />
            )}
            {cap &&
              (cap.role === "Viewer" ||
                available.length < availableRoles.length) && (
                <Notice>
                  {cap.role === "Viewer"
                    ? t("web.spaceManage.membersData.readOnlyCapReason", {
                        name: selected.name,
                        organization: org,
                        role: spaceRoleName(t, "viewer"),
                      })
                    : t.rich("web.spaceManage.addPeople.highestCapNote", {
                        role: spaceRoleName(t, cap.role.toLowerCase()),
                        setBy: cap.setBy,
                        bdi: (chunks) => <bdi>{chunks}</bdi>,
                      })}
                </Notice>
              )}
          </>
        )}
        <div role="status" className={css.pickNote}>
          {note && selected?.id === id && !already && <Notice>{note}</Notice>}
        </div>
      </form>
    </Modal>
  );
}

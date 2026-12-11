"use client";

import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { ChevronDown, Lock } from "lucide-react";
import {
  useId,
  useImperativeHandle,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { Icon } from "../../../icon";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "../../../patterns/confirm-dialog";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
  type PhoneSheetProps,
  type PhoneSheetTriggerProps,
} from "../../../patterns/phone-sheet";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import {
  Menu,
  MenuContent,
  MenuGroupLabel,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
  type MenuContentProps,
  type MenuProps,
  type MenuTriggerProps,
} from "../../../primitives/menu";
import { Spinner } from "../../../primitives/spinner";
import { AgentMark } from "../../shared/agent-mark";
import {
  firstName,
  formatAgentCount,
  formatMoreAgents,
  matchesRoleChange,
  roleLabel,
  roleWithArticle,
  snapshotRoleChange,
  type MemberRoleOption,
  type RoleChangeImpact,
  type RolePickerPerson,
} from "./roles";
import styles from "./role-picker.module.css";

type RoleSelectionProps = {
  current: string;
  roles: readonly MemberRoleOption[];
  lockedReason?: string;
  onRoleChange: (role: string) => void;
};

function roleCaption(person: RolePickerPerson) {
  const whose = person.self ? "Your" : `${person.name}'s`;
  return `${whose} role in ${person.organization}`;
}

function RoleDetails({
  option,
  id,
}: {
  option: MemberRoleOption;
  id?: string;
}) {
  return (
    <>
      <span className={styles.roleText}>
        <span className={styles.roleName}>
          <span id={id ? `${id}-name` : undefined}>{option.label}</span>
        </span>
        <span
          id={id ? `${id}-description` : undefined}
          className={styles.roleDescription}
        >
          {option.description}
        </span>
      </span>
    </>
  );
}

function LockedReason({ children, id }: { children: string; id: string }) {
  return (
    <p id={id} className={styles.lockedReason}>
      <Icon icon={Lock} className={styles.smallIcon} />
      <span>{children}</span>
    </p>
  );
}

type PersonSelectionProps = Omit<RoleSelectionProps, "current"> & {
  person: RolePickerPerson;
  impactFor?: (roleId: string) => RoleChangeImpact | undefined;
};

function useRolePreview(
  {
    person,
    roles,
    impactFor,
    lockedReason,
    onRoleChange,
  }: PersonSelectionProps,
  available: boolean,
) {
  const [preview, setPreview] = useState<{
    person: RolePickerPerson;
    option: MemberRoleOption;
    impact: RoleChangeImpact;
    closing?: true;
  } | null>(null);
  function canConfirm() {
    return (
      preview &&
      !preview.closing &&
      available &&
      !lockedReason &&
      preview.person.id === person.id &&
      preview.person.current === person.current &&
      preview.person.name === person.name &&
      preview.person.self === person.self &&
      preview.person.organization === person.organization &&
      matchesRoleChange(preview, roles, impactFor)
    );
  }

  const open = !!canConfirm();

  if (preview && !preview.closing && !open) {
    setPreview({ ...preview, closing: true });
  }

  return {
    preview,
    open,
    choose: (next: string | null) => {
      if (lockedReason || next === person.current || preview) return;
      const option = roles.find(({ id }) => id === next);
      if (!option) return;
      const impact = impactFor?.(option.id);
      if (impact)
        setPreview({
          person: { ...person },
          ...snapshotRoleChange(option, impact),
        });
      else onRoleChange(option.id);
    },
    close() {
      setPreview((current) => current && { ...current, closing: true });
    },
    clear() {
      setPreview(null);
    },
    confirm: () => {
      if (preview && canConfirm()) onRoleChange(preview.option.id);
    },
  };
}

export type RolePickerProps = PersonSelectionProps &
  Pick<MenuProps, "open" | "defaultOpen" | "onOpenChange"> & {
    /** A custom trigger renders its own busy graphic. */
    trigger?: MenuTriggerProps["render"];
    menuAnchor?: MenuContentProps["anchor"];
    /** A change is on its way: the trigger keeps its role and focus, and its menu stays closed. */
    loading?: boolean;
    /** The trigger, for returning focus after a change. */
    ref?: Ref<HTMLButtonElement>;
  };

export function RolePicker({
  person,
  roles,
  lockedReason,
  impactFor,
  onRoleChange,
  trigger,
  menuAnchor,
  loading,
  ref,
  open: controlledOpen,
  defaultOpen,
  onOpenChange,
}: RolePickerProps) {
  const { current } = person;
  const [uncontrolledOpen, setUncontrolledOpen] = useState(
    defaultOpen ?? false,
  );
  const open = !loading && (controlledOpen ?? uncontrolledOpen);
  if (loading && uncontrolledOpen) setUncontrolledOpen(false);

  const impact = useRolePreview(
    { person, roles, lockedReason, impactFor, onRoleChange },
    open,
  );
  const triggerRef = useRef<HTMLButtonElement>(null);
  useImperativeHandle(ref, () => triggerRef.current as HTMLButtonElement);
  const menuRef = useRef<HTMLDivElement>(null);
  const restoreRoleFocus = useRef<string | null>(null);
  const captionId = useId();
  const lockedId = useId();
  const caption = roleCaption(person);
  const label = roleLabel(roles, current);

  return (
    <>
      <Menu
        open={open}
        presentation="popover"
        modal={false}
        onOpenChange={(next, details) => {
          if ((next && loading) || (!next && impact.open)) {
            details.cancel();
            return;
          }
          onOpenChange?.(next, details);
          if (details.canceled) return;
          if (controlledOpen === undefined) setUncontrolledOpen(next);
          if (next && ["keyboard", "virtual"].includes(details.source)) {
            requestAnimationFrame(() => {
              const menu = menuRef.current;
              if (!menu?.hasAttribute("data-open")) return;
              menu
                .querySelector<HTMLElement>(
                  '[role="menuitemradio"][aria-checked="true"]',
                )
                ?.focus({ preventScroll: true });
            });
          }
        }}
      >
        <MenuTrigger
          ref={triggerRef}
          render={trigger}
          className={trigger ? undefined : styles.trigger}
          aria-busy={loading || undefined}
          aria-disabled={loading || undefined}
          aria-label={`Role for ${person.self ? "you" : person.name}: ${label}`}
        >
          {trigger ? undefined : (
            <>
              <span className={styles.triggerLabel}>{label}</span>
              {loading ? (
                <Spinner />
              ) : (
                <Icon icon={ChevronDown} className={styles.smallIcon} />
              )}
            </>
          )}
        </MenuTrigger>
        <MenuContent
          align="end"
          variant="compact"
          anchor={menuAnchor}
          sideOffset={menuAnchor ? -4 : undefined}
          className={styles.menu}
          ref={menuRef}
          aria-labelledby={captionId}
          aria-describedby={lockedReason ? lockedId : undefined}
        >
          <MenuRadioGroup
            value={current}
            onValueChange={(value, details) => {
              details.cancel();
              if (open) impact.choose(value);
            }}
          >
            <MenuGroupLabel id={captionId}>{caption}</MenuGroupLabel>
            {lockedReason && (
              <LockedReason id={lockedId}>{lockedReason}</LockedReason>
            )}
            {roles.map((option) => (
              <MenuRadioItem
                key={option.id}
                value={option.id}
                label={option.label}
                data-role-value={option.id}
                className={styles.menuItem}
                disabled={!!lockedReason && option.id !== current}
              >
                <RoleDetails option={option} />
                <MenuItemIndicator keepMounted />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuContent>
      </Menu>
      {impact.preview && (
        <RoleImpactDialog
          person={impact.preview.person}
          currentLabel={roleLabel(roles, impact.preview.person.current)}
          option={impact.preview.option}
          impact={impact.preview.impact}
          open={impact.open}
          finalFocus={loading ? () => triggerRef.current : undefined}
          onOpenChange={(next) => {
            if (next) return;
            restoreRoleFocus.current = impact.open ? person.id : null;
            impact.close();
          }}
          onOpenChangeComplete={(next) => {
            if (next) return;
            if (restoreRoleFocus.current === person.id && !lockedReason) {
              // A caller can close the menu on a role change, leaving only its trigger.
              const item = open
                ? menuRef.current?.querySelector<HTMLElement>(
                    `[data-role-value="${CSS.escape(impact.preview?.option.id ?? "")}"]`,
                  )
                : null;
              const target = item ?? triggerRef.current;
              target?.focus({ preventScroll: true });
            }
            restoreRoleFocus.current = null;
            impact.clear();
          }}
          onConfirm={impact.confirm}
        />
      )}
    </>
  );
}

export type RolePickerRadiosProps = RoleSelectionProps & {
  label: string;
  variant?: "list" | "cards";
  name?: string;
  "aria-labelledby"?: string;
  ref?: Ref<HTMLDivElement>;
};

export function RolePickerRadios({
  current,
  roles,
  lockedReason,
  onRoleChange,
  label,
  variant = "list",
  name,
  "aria-labelledby": labelledBy,
  ref,
}: RolePickerRadiosProps) {
  const id = useId();
  return (
    <RadioGroup
      name={name}
      ref={ref}
      value={current}
      onValueChange={(next: string | null) => {
        if (
          next !== null &&
          !lockedReason &&
          next !== current &&
          roles.some(({ id }) => id === next)
        )
          onRoleChange(next);
      }}
      aria-label={labelledBy ? undefined : label}
      aria-labelledby={labelledBy}
      aria-describedby={lockedReason ? `${id}-locked` : undefined}
      className={styles.radios}
      data-variant={variant}
    >
      {lockedReason && (
        <LockedReason id={`${id}-locked`}>{lockedReason}</LockedReason>
      )}
      {roles.map((option) => {
        const optionId = `${id}-${encodeURIComponent(option.id)}`;
        return (
          <Radio
            key={option.id}
            value={option.id}
            data-role-value={option.id}
            className={styles.radio}
            disabled={!!lockedReason && option.id !== current}
            aria-labelledby={`${optionId}-name`}
            aria-describedby={`${optionId}-description`}
          >
            <span className={styles.radioMark} aria-hidden="true">
              <RadioIndicator className={styles.radioIndicator} />
            </span>
            <RoleDetails id={optionId} option={option} />
          </Radio>
        );
      })}
    </RadioGroup>
  );
}

function impactActions(
  person: RolePickerPerson,
  currentLabel: string,
  option: MemberRoleOption,
) {
  const name = firstName(person.name);
  return {
    keep: person.self
      ? "Keep your role"
      : `Keep ${name} ${roleWithArticle({ ...option, label: currentLabel })}`,
    confirm: `Make ${person.self ? "yourself" : name} ${roleWithArticle(option)}`,
    now: `${person.self ? "You keep" : `${name} keeps`} reading ${person.organization}.`,
  };
}

function ImpactAgent({ agent }: { agent: RoleChangeImpact["agents"][number] }) {
  return (
    <span className={styles.impactAgent}>
      <AgentMark
        name={agent.name}
        harness={agent.harness}
        tone={agent.tone}
        nested
      />
      <span className={styles.onlyReads}>only reads</span>
    </span>
  );
}

export type RoleImpactDialogProps = Pick<
  ConfirmDialogProps,
  | "open"
  | "defaultOpen"
  | "onOpenChange"
  | "onOpenChangeComplete"
  | "onConfirm"
  | "finalFocus"
  | "trigger"
> & {
  person: RolePickerPerson;
  impact: RoleChangeImpact;
  currentLabel: string;
  option: MemberRoleOption;
};

export function RoleImpactDialog({
  person,
  impact,
  currentLabel,
  option,
  ...props
}: RoleImpactDialogProps) {
  const labels = impactActions(person, currentLabel, option);
  const moreAgents = impact.moreAgents ?? 0;
  return (
    <ConfirmDialog
      {...props}
      presentation="dialog"
      title={`${labels.confirm}?`}
      cancelLabel={labels.keep}
      confirmLabel={labels.confirm}
      consequences={
        <dl className={styles.impactDetails}>
          <div>
            <dt>Now</dt>
            <dd>{labels.now}</dd>
          </div>
          <div>
            <dt>Stops</dt>
            <dd>
              {impact.agents.length ? (
                <ul className={styles.impactAgents}>
                  {impact.agents.map((agent, index) => (
                    <li key={index}>
                      <ImpactAgent agent={agent} />
                    </li>
                  ))}
                  {moreAgents > 0 && (
                    <li>and {formatMoreAgents(moreAgents)}, the same</li>
                  )}
                </ul>
              ) : moreAgents > 0 ? (
                `${formatAgentCount(moreAgents)} only ${moreAgents === 1 ? "reads" : "read"}`
              ) : (
                "No agents"
              )}
            </dd>
          </div>
          <div>
            <dt>Passes</dt>
            <dd className={styles.passes}>{impact.passes}</dd>
          </div>
        </dl>
      }
    />
  );
}

export type RolePickerSheetProps = PersonSelectionProps &
  Pick<PhoneSheetProps, "open" | "defaultOpen" | "onOpenChange"> & {
    trigger?: PhoneSheetTriggerProps["render"];
    children?: ReactNode;
  };

export function RolePickerSheet({
  person,
  roles,
  lockedReason,
  impactFor,
  onRoleChange,
  onOpenChange,
  trigger,
  children,
  ...sheetProps
}: RolePickerSheetProps) {
  const impact = useRolePreview(
    { person, roles, lockedReason, impactFor, onRoleChange },
    sheetProps.open !== false,
  );
  const radios = useRef<HTMLDivElement>(null);

  return (
    <PhoneSheet
      {...sheetProps}
      onOpenChange={(next, details) => {
        onOpenChange?.(next, details);
        if (!next && !details.canceled) impact.close();
      }}
    >
      {trigger && <PhoneSheetTrigger render={trigger} />}
      <PhoneSheetContent
        initialFocus='[role="radio"][aria-checked="true"]'
        title={
          <span className={styles.sheetTitle}>
            <Avatar aria-hidden="true">
              <AvatarFallback>
                {Array.from(person.name.trim())[0]}
              </AvatarFallback>
            </Avatar>
            <span className={styles.sheetName}>
              {person.name}
              <span className={styles.sheetContext} aria-hidden="true">
                Role in {person.organization}
              </span>
            </span>
          </span>
        }
      >
        <RolePickerRadios
          ref={radios}
          label={roleCaption(person)}
          current={person.current}
          roles={roles}
          lockedReason={lockedReason}
          onRoleChange={impact.choose}
        />
        {impact.preview && (
          <RoleImpactDialog
            person={impact.preview.person}
            currentLabel={roleLabel(roles, impact.preview.person.current)}
            option={impact.preview.option}
            impact={impact.preview.impact}
            open={impact.open}
            onOpenChange={(next) => {
              if (!next) impact.close();
            }}
            onOpenChangeComplete={(next) => {
              if (!next) impact.clear();
            }}
            onConfirm={impact.confirm}
            finalFocus={() =>
              radios.current?.querySelector<HTMLElement>(
                '[role="radio"][aria-checked="true"]',
              ) ?? null
            }
          />
        )}
        {children}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

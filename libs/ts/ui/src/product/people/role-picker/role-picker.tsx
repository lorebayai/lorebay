"use client";

import type { Translate } from "../../../../messages";
import { useTranslations } from "#translator";
import { Radio, RadioGroup, RadioIndicator } from "@ui-sdk/react/radio";
import { ArrowLeft, ChevronDown, Lock } from "lucide-react";
import {
  useEffect,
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
  type ConfirmDialogRow,
  type ConfirmDialogSection,
} from "../../../patterns/confirm-dialog";
import {
  PhoneSheet,
  PhoneSheetContent,
  PhoneSheetTrigger,
  type PhoneSheetProps,
  type PhoneSheetTriggerProps,
} from "../../../patterns/phone-sheet";
import { FullScreenView } from "../../../patterns/full-screen-view";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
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
  currentRoleChange,
  roleLabel,
  snapshotRoleChange,
  type MemberRoleOption,
  type RoleChangeImpact,
  type RoleChangePreview,
  type RoleImpactFor,
  type RolePickerPerson,
} from "./roles";
import styles from "./role-picker.module.css";

type RoleSelectionProps = {
  current: string;
  roles: readonly MemberRoleOption[];
  lockedReason?: string;
  onRoleChange: (role: string) => void;
};

export function roleCaption(t: Translate, person: RolePickerPerson) {
  return t("ui.people.rolePicker.caption", {
    self: person.self ? "yes" : "no",
    name: `\u2068${person.name}\u2069`,
    organization: `\u2068${person.organization}\u2069`,
  });
}

export function RoleDetails({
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
          {option.badge && (
            <span className={styles.roleBadge}>{option.badge}</span>
          )}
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
  impactFor?: RoleImpactFor;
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
  const [preview, setPreview] = useState<
    (RoleChangePreview & { person: RolePickerPerson; closing?: true }) | null
  >(null);
  function currentPreview() {
    if (
      preview &&
      !preview.closing &&
      available &&
      !lockedReason &&
      preview.person.id === person.id &&
      preview.person.current === person.current &&
      preview.person.name === person.name &&
      preview.person.self === person.self &&
      preview.person.organization === person.organization
    ) {
      return currentRoleChange(preview, roles, impactFor);
    }
  }

  const current = currentPreview();
  const open = !!current;

  if (preview && !preview.closing && !open) {
    setPreview({ ...preview, closing: true });
  }

  return {
    preview: preview && { ...preview, ...current },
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
      const current = currentPreview();
      if (current) onRoleChange(current.option.id);
    },
  };
}

export type RolePickerProps = PersonSelectionProps &
  Pick<MenuProps, "open" | "defaultOpen" | "onOpenChange"> & {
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
  onOpenChange,
  ...menuProps
}: RolePickerProps) {
  const t = useTranslations();
  const { current } = person;
  const impact = useRolePreview(
    { person, roles, lockedReason, impactFor, onRoleChange },
    menuProps.open !== false,
  );
  const triggerRef = useRef<HTMLButtonElement>(null);
  useImperativeHandle(ref, () => triggerRef.current as HTMLButtonElement);
  const menuRef = useRef<HTMLDivElement>(null);
  const restoreRoleFocus = useRef<string | null>(null);
  const captionId = useId();
  const lockedId = useId();
  const caption = roleCaption(t, person);
  const label = roleLabel(roles, current);

  return (
    <>
      <Menu
        {...menuProps}
        presentation="popover"
        modal={false}
        onOpenChange={(next, details) => {
          if ((next && loading) || (!next && impact.open)) {
            details.cancel();
            return;
          }
          onOpenChange?.(next, details);
          if (
            next &&
            !details.canceled &&
            ["keyboard", "virtual"].includes(details.source)
          ) {
            requestAnimationFrame(() => {
              menuRef.current
                ?.querySelector<HTMLElement>(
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
          aria-label={t("ui.people.rolePicker.roleFor", {
            self: person.self ? "yes" : "no",
            name: `\u2068${person.name}\u2069`,
            role: label,
          })}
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
              impact.choose(value);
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
          onOpenChange={(next) => {
            if (next) return;
            restoreRoleFocus.current = impact.open ? person.id : null;
            impact.close();
          }}
          onOpenChangeComplete={(next) => {
            if (next) return;
            if (restoreRoleFocus.current === person.id && !lockedReason) {
              // A caller can close the menu on a role change, leaving only its trigger.
              const item =
                menuProps.open === false
                  ? null
                  : menuRef.current?.querySelector<HTMLElement>(
                      `[data-role-value="${CSS.escape(impact.preview?.option.id ?? "")}"]`,
                    );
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
  t: Translate,
  person: RolePickerPerson,
  currentLabel: string,
  option: MemberRoleOption,
) {
  const self = person.self ? "yes" : "no";
  const fullName = `\u2068${person.name}\u2069`;
  const shortName = `\u2068${firstName(person.name)}\u2069`;
  const role = option.label;
  const roleId = option.id;
  return {
    keep: person.self
      ? t("ui.people.rolePicker.keepYourRole")
      : t("ui.people.rolePicker.keepNamedRole", {
          name: fullName,
          role: currentLabel,
          roleId: person.current,
        }),
    confirm: t("ui.people.rolePicker.makeRoleButton", {
      self,
      name: fullName,
      role,
      roleId,
    }),
    chooserConfirm: t("ui.people.rolePicker.makeRole", {
      self,
      name: shortName,
      role,
      roleId,
    }),
    title: t("ui.people.rolePicker.makeRoleTitle", {
      self,
      name: fullName,
      role,
      roleId,
    }),
    now: t("ui.people.rolePicker.keepReading", {
      self,
      name: fullName,
      organization: `\u2068${person.organization}\u2069`,
    }),
    nowPhone: t("ui.people.rolePicker.keepReadingPhone", {
      self,
      name: fullName,
    }),
  };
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
  | "notice"
  | "children"
  | "consequences"
  | "confirmDisabled"
  | "confirmLoading"
  | "confirmLoadingLabel"
  | "dismissible"
> & {
  person: RolePickerPerson;
  impact: RoleChangeImpact;
  /** Replaces the Now row's line that the person keeps reading. */
  nowContent?: ReactNode;
  /** Optional summary rows added to the visible facts before the disclosure on desktop. */
  passFacts?: readonly ConfirmDialogRow[];
  /** Concise handoff sentence folded into the phone summary instead of desktop rows. */
  passSummary?: string;
  /** Whether to show the Stops row. Defaults to true. */
  showStops?: boolean;
  /** Whether to show the Passes row. Defaults to true. */
  showPasses?: boolean;
  /** Replaces the plain text in the Passes row with structured effects. */
  passesContent?: ReactNode;
  /** Shows a Returns row for rights that come back. */
  returnsContent?: ReactNode;
  /** Additional lines always placed inside "See what changes". */
  extraDetails?: ReactNode;
  currentLabel: string;
  option: MemberRoleOption;
  presentation?: "dialog" | "sheet" | "full";
};

export function RoleImpactDialog({
  person,
  impact,
  nowContent,
  passFacts,
  passSummary,
  showStops = true,
  showPasses = true,
  passesContent,
  returnsContent,
  extraDetails,
  currentLabel,
  option,
  presentation = "dialog",
  ...props
}: RoleImpactDialogProps) {
  const t = useTranslations();
  const labels = impactActions(t, person, currentLabel, option);
  const moreAgents = impact.moreAgents ?? 0;
  const totalAgents = impact.agents.length + moreAgents;
  const singleAgent =
    impact.agents.length === 1 && moreAgents === 0
      ? impact.agents[0]
      : undefined;

  const hasAgentStop = showStops && totalAgents > 0;
  const agentInSentence = hasAgentStop && nowContent === undefined;
  const self = person.self ? "yes" : "no";
  const fullName = `\u2068${person.name}\u2069`;
  const orgName = `\u2068${person.organization}\u2069`;
  const namedAgent = singleAgent?.name.trim();

  const facts: ConfirmDialogRow[] = [];
  if (hasAgentStop && !agentInSentence) {
    facts.push(
      singleAgent
        ? [
            <span className={styles.impactAgent} key={singleAgent.name}>
              <AgentMark
                name={singleAgent.name}
                harness={singleAgent.harness}
                tone={singleAgent.tone}
                nested
              />
            </span>,
            t("ui.people.rolePicker.canOnlyReadToo"),
            `agent:${singleAgent.name}`,
          ]
        : [
            t("ui.people.rolePicker.agentsCount", { count: totalAgents }),
            t("ui.people.rolePicker.canOnlyReadToo"),
            "agents-read-only",
          ],
    );
  }
  if (passFacts?.length) {
    for (const row of passFacts) {
      if (facts.length < 3) facts.push(row);
    }
  }

  const details: ConfirmDialogSection[] = [];
  if (showStops && totalAgents > 0) {
    const agentRows: ConfirmDialogRow[] = impact.agents.map((agent, index) => [
      <span
        className={styles.impactAgent}
        key={`${String(index)}:${agent.name}`}
      >
        <AgentMark
          name={agent.name}
          harness={agent.harness}
          tone={agent.tone}
          nested
        />
      </span>,
      t("ui.people.rolePicker.onlyReads"),
      `detail-agent:${String(index)}:${agent.name}`,
    ]);
    if (moreAgents > 0) {
      agentRows.push([
        t("ui.people.rolePicker.moreAgents", { count: moreAgents }),
        "",
        "more-agents",
      ]);
    }
    details.push({
      id: "agents",
      heading: t("ui.people.rolePicker.agentsHeading"),
      rows: agentRows,
    });
  }
  if (showPasses) {
    const passBody = passesContent ?? impact.passes;
    if (passBody !== "") {
      details.push({
        id: "passes",
        heading: t("ui.people.rolePicker.passes"),
        contentStyle: "plain",
        content: <div className={styles.passes}>{passBody}</div>,
      });
    }
  }
  if (returnsContent !== undefined && returnsContent !== null) {
    details.push({
      id: "returns",
      heading: t("ui.people.rolePicker.returns"),
      contentStyle: "plain",
      content: <div className={styles.passes}>{returnsContent}</div>,
    });
  }
  if (extraDetails !== undefined && extraDetails !== null) {
    details.push({
      id: "other-changes",
      heading: t("ui.people.rolePicker.otherChanges"),
      contentStyle: "plain",
      content: <div className={styles.passes}>{extraDetails}</div>,
    });
  }

  const isSheet = presentation === "sheet";
  const defaultSentence = agentInSentence
    ? isSheet
      ? namedAgent
        ? t("ui.people.rolePicker.keepReadingWithAgentPhone", {
            self,
            name: fullName,
            agent: `\u2068${namedAgent}\u2069`,
          })
        : t("ui.people.rolePicker.keepReadingWithAgentsPhone", {
            self,
            name: fullName,
            count: totalAgents,
          })
      : namedAgent
        ? t("ui.people.rolePicker.keepReadingWithAgent", {
            self,
            name: fullName,
            agent: `\u2068${namedAgent}\u2069`,
            organization: orgName,
          })
        : t("ui.people.rolePicker.keepReadingWithAgents", {
            self,
            name: fullName,
            count: totalAgents,
            organization: orgName,
          })
    : isSheet && showStops
      ? labels.nowPhone
      : labels.now;
  const baseDescription = nowContent ?? defaultSentence;
  const phoneSummaryParts: ReactNode[] = [baseDescription];
  if (isSheet) {
    const repeatAgent = hasAgentStop && !agentInSentence;
    const named = singleAgent?.name.trim();
    if (repeatAgent && passSummary) {
      const agentClause = named
        ? t("ui.people.rolePicker.namedAgentReadsOnlyShort", {
            name: `\u2068${named}\u2069`,
          })
        : t("ui.people.rolePicker.agentReadsOnlyShort", {
            count: totalAgents,
          });
      phoneSummaryParts.push(
        `${agentClause}; ${passSummary.charAt(0).toLowerCase()}${passSummary.slice(1)}`,
      );
    } else if (repeatAgent) {
      phoneSummaryParts.push(
        named
          ? t("ui.people.rolePicker.namedAgentReadsOnlyToo", {
              name: `\u2068${named}\u2069`,
            })
          : t("ui.people.rolePicker.agentReadsOnlyToo", {
              count: totalAgents,
            }),
      );
    } else if (passSummary) {
      phoneSummaryParts.push(passSummary);
    }
  }
  const description =
    isSheet && phoneSummaryParts.length > 1
      ? phoneSummaryParts.map((part, index) => (
          <span key={String(index)}>
            {index > 0 ? " " : null}
            {part}
          </span>
        ))
      : baseDescription;

  return (
    <ConfirmDialog
      {...props}
      presentation={presentation}
      title={labels.title}
      description={description}
      facts={isSheet ? [] : facts}
      details={details}
      cancelLabel={labels.keep}
      confirmLabel={labels.confirm}
    />
  );
}

export type RolePickerFullScreenProps = {
  person: RolePickerPerson;
  roles: readonly MemberRoleOption[];
  lockedReason?: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onRoleChange: (role: string) => void;
  finalFocus?: () => HTMLElement | null | undefined;
};

export function RolePickerFullScreen({
  open,
  finalFocus,
  ...props
}: RolePickerFullScreenProps) {
  const wasOpen = useRef(false);
  useEffect(() => {
    if (open) {
      wasOpen.current = true;
      return;
    }
    if (!wasOpen.current) return;
    wasOpen.current = false;
    finalFocus?.()?.focus({ preventScroll: true });
  }, [open, finalFocus]);
  if (!open) return null;
  return <RolePickerFullScreenOpen {...props} open finalFocus={finalFocus} />;
}

function RolePickerFullScreenOpen({
  person,
  roles,
  lockedReason,
  open,
  onOpenChange,
  onRoleChange,
  finalFocus,
}: RolePickerFullScreenProps) {
  const t = useTranslations();
  const [draft, setDraft] = useState(person.current);
  const selected = roles.find(({ id }) => id === draft);
  const changed = selected !== undefined && draft !== person.current;
  const confirmLabel =
    selected && draft !== person.current
      ? impactActions(t, person, roleLabel(roles, person.current), selected)
          .chooserConfirm
      : t("ui.people.rolePicker.chooseNewRole");
  function close() {
    onOpenChange(false);
  }
  return (
    <FullScreenView
      active={open}
      title={roleCaption(t, person)}
      closeAction={
        <IconButton
          icon={ArrowLeft}
          label={t("ui.people.rolePicker.back")}
          size="touch"
          onClick={close}
        />
      }
      actionLayout="stack"
      onDismiss={close}
      finalFocus={finalFocus}
      actions={
        <>
          <Button
            variant="primary"
            disabled={!changed}
            onClick={() => {
              if (!changed) return;
              onRoleChange(draft);
              close();
            }}
          >
            {confirmLabel}
          </Button>
          <Button variant="secondary" onClick={close}>
            {t("ui.people.rolePicker.cancel")}
          </Button>
        </>
      }
    >
      <RolePickerRadios
        label={roleCaption(t, person)}
        current={draft}
        roles={roles}
        lockedReason={lockedReason}
        onRoleChange={(next) => {
          setDraft(next);
        }}
      />
    </FullScreenView>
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
  const t = useTranslations();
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
                {t.rich("ui.people.rolePicker.roleIn", {
                  organization: person.organization,
                  name: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </span>
            </span>
          </span>
        }
      >
        <RolePickerRadios
          ref={radios}
          label={roleCaption(t, person)}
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

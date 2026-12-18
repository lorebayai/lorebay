"use client";

import { ActionDialog } from "../../../../shell/dialog-parts";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { Banner } from "@lorebay/ui/banner";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import {
  ConfirmDialog,
  type ConfirmDialogProps,
} from "@lorebay/ui/confirm-dialog";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Notice } from "@lorebay/ui/notice";
import { RadioGroup, RadioOption } from "@lorebay/ui/radio-group";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { SettingsHandoff, SettingsLayout } from "@lorebay/ui/settings-layout";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Tray, TrayHeader } from "@lorebay/ui/tray";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Archive,
  Bot,
  Globe2,
  LockKeyhole,
  Monitor,
  Settings2,
  Shield,
  SlidersHorizontal,
  Target,
  type LucideIcon,
} from "lucide-react";
import { Fragment, useContext, useId, useState, type ReactNode } from "react";
import { filled } from "../../../../slots";
import { SpaceNotice, type SpaceNoticeData } from "../space-notice";
import { isReleased } from "../../../../capabilities";
import { routePath } from "../../../../routes";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  routeIsVisible,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import css from "./space-settings-view.module.css";

type Choice = {
  value: string;
  description?: ReactNode;
  icon?: LucideIcon;
  disabled?: boolean;
};
type SpaceSettingEditor =
  | {
      kind: "text";
      label: string;
      initial: string;
      hint?: string;
      maxLength?: number;
      optional?: boolean;
    }
  | {
      kind: "radio" | "cards" | "select";
      label: string;
      initial: string;
      choices: readonly Choice[];
      hint?: ReactNode;
    };
export type SpaceSetting = {
  id: string;
  label: ReactNode;
  value: ReactNode;
  hint?: ReactNode;
  action?: ReactNode;
  saved?: boolean;
  reset?: () => void;
  /** Reset is hidden while `value` is this same plain text. */
  defaultValue?: string;
  edit?: {
    label: string;
    field: SpaceSettingEditor;
    onSave: (value: string) => string | undefined;
    verb?: string;
    error?: string;
    pending?: boolean;
  };
};
type SpaceSettingsSection = {
  title: string;
  icon: LucideIcon;
  rows: readonly SpaceSetting[];
  reset?: { label: string; onReset?: () => void };
};
export type SpaceSettingsConfirmation =
  | { kind: "danger"; dialog: ConfirmDialogProps }
  | {
      kind: "action";
      title: string;
      description: ReactNode;
      children?: ReactNode;
      label: string;
      cancelLabel?: string;
      onConfirm: () => void;
      pending?: boolean;
      error?: string;
    };
export type SpaceSettingsViewProps = {
  navigation: RouteNavigation;
  webBase?: string;
  namespace: string;
  spaceId: string;
  spaceSlug: string;
  revision?: string | number;
  organization: string;
  personal?: boolean;
  phone: boolean;
  state: "ready" | "loading" | "unknown" | "no-access";
  pending?: boolean;
  general: readonly SpaceSetting[];
  access?: {
    visibility: "Open" | "Private";
    onSave?: (value: "Open" | "Private") => string | undefined;
    privateLimit?: { line: string };
    rows?: readonly SpaceSetting[];
  };
  agents: readonly SpaceSetting[];
  danger: readonly SpaceSetting[];
  advanced?: SpaceAdvancedSettings;
  advancedOpen: boolean;
  onAdvanced: (open: boolean) => void;
  edit?: string;
  onEdit: (id?: string) => void;
  confirmation?: SpaceSettingsConfirmation;
  onCloseConfirmation: () => void;
  notice?: SpaceNoticeData;
  archive?: { byline: ReactNode; detail?: ReactNode; restore?: () => void };
  receipt?: string;
  refusal?: string;
  spaceBanner?: ReactNode;
  spaceAdvancedSettings?: ReactNode;
  visibilityConfirmNotice?: ReactNode;
  limitLineEnd?: ReactNode;
};

type SettingDefault = {
  defaultValue: string;
  saved?: boolean;
  onReset?: () => void;
};
type AdvancedChoice = SettingDefault & {
  onSave?: (value: string) => string | undefined;
  error?: string;
  pending?: boolean;
};
export type SpaceAdvancedSettings = {
  agentRole: AdvancedChoice & { value: "Contributor" | "Viewer" };
  agentApproval?: AdvancedChoice & {
    value: "Joins at once" | "Waits for a lead’s OK";
  };
  joinCode: {
    value: string;
    defaultValue?: string;
    saved?: boolean;
    onReset?: () => void;
    onReissue?: () => void;
  };
  healthThresholds?: {
    rows: readonly (SpaceSetting & { defaultValue: string })[];
    onReset?: () => void;
  };
};

// A no-break space keeps the dot from starting a wrapped line.
const separator = "\u00a0· ";

function atDefault({ value, defaultValue }: SpaceSetting) {
  return defaultValue !== undefined && value === defaultValue;
}

function Reset({
  label,
  disabled,
  size = "page-action",
  onReset,
}: {
  label: string;
  disabled: boolean;
  size?: "sm" | "page-action";
  onReset?: () => void;
}) {
  return (
    onReset && (
      <Button
        size={size}
        variant="ghost"
        aria-label={`Reset ${label}`}
        disabled={disabled}
        focusableWhenDisabled
        onClick={onReset}
      >
        Reset
      </Button>
    )
  );
}

function advancedChoice(
  id: string,
  label: string,
  setting: AdvancedChoice & { value: string },
  choices: readonly string[],
  description?: string,
): SpaceSetting {
  return {
    id,
    label,
    value: setting.value,
    hint: [`Default: ${setting.defaultValue}`, description]
      .filter(Boolean)
      .join(separator),
    saved: setting.saved,
    reset: setting.onReset,
    defaultValue: setting.defaultValue,
    edit: setting.onSave && {
      label: `Edit ${label}`,
      field: {
        kind: "radio",
        label,
        initial: setting.value,
        choices: choices.map((value) => ({ value })),
      },
      onSave: setting.onSave,
      error: setting.error,
      pending: setting.pending,
    },
  };
}

function advancedRows(
  settings: SpaceAdvancedSettings,
  personal?: boolean,
  locked = false,
): SpaceSetting[] {
  const role = advancedChoice(
    "agent-role",
    "Agents join as",
    settings.agentRole,
    ["Contributor", "Viewer"],
    "Never above the person who runs them.",
  );
  const approval =
    settings.agentApproval &&
    advancedChoice("agent-approval", "A new agent", settings.agentApproval, [
      "Joins at once",
      "Waits for a lead’s OK",
    ]);
  return [
    role,
    ...(!personal && approval ? [approval] : []),
    {
      id: "join-code",
      label: "Join code",
      value: settings.joinCode.value,
      saved: settings.joinCode.saved,
      reset: settings.joinCode.onReset,
      defaultValue: settings.joinCode.defaultValue,
      action: settings.joinCode.onReissue && (
        <Button
          variant="ghost"
          size="page-action"
          disabled={locked}
          onClick={settings.joinCode.onReissue}
        >
          Make a new join code
        </Button>
      ),
    },
  ];
}

function healthSection({
  rows,
  onReset,
}: NonNullable<
  SpaceAdvancedSettings["healthThresholds"]
>): SpaceSettingsSection {
  return {
    title: "Goal health",
    icon: Target,
    rows: rows.map((row) => ({
      ...row,
      hint: (
        <>
          {row.hint}
          {row.hint && separator}Default: {row.defaultValue}
        </>
      ),
    })),
    reset: { label: "goal health thresholds", onReset },
  };
}

function advancedSections(
  settings?: SpaceAdvancedSettings,
  personal?: boolean,
  locked = false,
): SpaceSettingsSection[] {
  if (!settings) return [];
  return [
    {
      title: "Agent rules",
      icon: SlidersHorizontal,
      rows: advancedRows(settings, personal, locked),
    },
    ...(!personal && settings.healthThresholds
      ? [healthSection(settings.healthThresholds)]
      : []),
  ];
}

function accessRows(
  organization: string,
  access: NonNullable<SpaceSettingsViewProps["access"]>,
  limitLineEnd: ReactNode,
): SpaceSetting[] {
  const descriptions = {
    Open: `anyone in ${organization} can find and join it`,
    Private:
      "only its members and anyone with reach into every space can find it",
  };
  const save = access.onSave;
  return [
    {
      id: "visibility",
      label: "Who can find the space",
      value: `${access.visibility}${separator}${descriptions[access.visibility]}.`,
      hint: access.privateLimit && (
        <>
          {access.privateLimit.line}
          {filled(limitLineEnd) && " "}
          {limitLineEnd}
        </>
      ),
      edit: save && {
        label: "Edit who can find the space",
        field: {
          kind: "cards",
          label: "Who can find the space",
          initial: access.visibility,
          choices: [
            { value: "Open", icon: Globe2, description: descriptions.Open },
            {
              value: "Private",
              icon: LockKeyhole,
              description: descriptions.Private,
              disabled: Boolean(access.privateLimit),
            },
          ],
        },
        onSave: (value) =>
          value === "Open" || (value === "Private" && !access.privateLimit)
            ? save(value)
            : access.privateLimit?.line,
      },
    },
    ...(access.rows ?? []),
  ];
}

function Editor({
  edit,
  cancel,
  confirmNotice,
  locked = false,
}: {
  edit: NonNullable<SpaceSetting["edit"]>;
  cancel: () => void;
  confirmNotice?: ReactNode;
  locked?: boolean;
}) {
  const { field, onSave, verb = "Save", pending = false } = edit;
  const busy = pending || locked;
  const [value, setValue] = useState(field.initial);
  const [error, setError] = useState(edit.error);
  const [prevEditError, setPrevEditError] = useState(edit.error);
  if (edit.error !== prevEditError) {
    setPrevEditError(edit.error);
    setError(edit.error);
  }
  const id = useId();
  let input: ReactNode;
  if (field.kind === "text") {
    input = (
      <Field invalid={!!error}>
        <VisuallyHidden>
          <FieldLabel htmlFor={id}>{field.label}</FieldLabel>
        </VisuallyHidden>
        <Input
          id={id}
          value={value}
          maxLength={field.maxLength}
          disabled={busy}
          onChange={(event) => {
            setValue(event.currentTarget.value);
            setError(undefined);
          }}
        />
        {field.hint && <FieldDescription>{field.hint}</FieldDescription>}
        {error && <FieldError>{error}</FieldError>}
      </Field>
    );
  } else if (field.kind === "select") {
    input = (
      <Field invalid={!!error}>
        <VisuallyHidden>
          <FieldLabel htmlFor={id}>{field.label}</FieldLabel>
        </VisuallyHidden>
        <Select
          value={value || null}
          disabled={busy}
          onValueChange={(next) => {
            setValue(next ?? "");
            setError(undefined);
          }}
        >
          <SelectTrigger id={id}>
            <SelectValue placeholder={field.label} />
          </SelectTrigger>
          <SelectContent>
            <SelectList>
              {field.choices.map(({ value, disabled }) => (
                <SelectItem key={value} value={value} disabled={disabled}>
                  {value}
                </SelectItem>
              ))}
            </SelectList>
          </SelectContent>
        </Select>
        {field.hint && <FieldDescription>{field.hint}</FieldDescription>}
        {error && <FieldError>{error}</FieldError>}
      </Field>
    );
  } else {
    input = (
      <>
        <RadioGroup
          aria-label={field.label}
          variant={field.kind === "cards" ? "cards" : undefined}
          value={value}
          onValueChange={(next) => {
            setValue(String(next));
            setError(undefined);
          }}
        >
          {field.choices.map(({ value, description, icon, disabled }) => (
            <RadioOption
              key={value}
              value={value}
              label={value}
              description={description}
              icon={icon}
              disabled={busy || disabled}
            />
          ))}
        </RadioGroup>
        {field.hint}
      </>
    );
  }
  const canSave =
    field.kind === "text"
      ? value.trim() !== "" || field.optional
      : field.choices.some(
          (choice) => choice.value === value && !choice.disabled,
        );
  return (
    <form
      className={css.editor}
      aria-label={edit.label}
      onSubmit={(event) => {
        event.preventDefault();
        if (busy || !canSave) return;
        setError(onSave(value.trim()));
      }}
    >
      {input}
      {error && field.kind !== "text" && field.kind !== "select" && (
        <Notice tone="danger" role="alert">
          {error}
        </Notice>
      )}
      {field.initial === "Open" && value === "Private" && confirmNotice}
      <div className={css.actions}>
        <Button
          variant="primary"
          size="page-action"
          type="submit"
          disabled={busy || !canSave}
          loading={pending}
          loadingLabel={verb}
        >
          {verb}
        </Button>
        <Button
          variant="ghost"
          size="page-action"
          disabled={busy}
          onClick={cancel}
        >
          Cancel
        </Button>
      </div>
    </form>
  );
}

function editorKey(
  id: string,
  { field, verb }: NonNullable<SpaceSetting["edit"]>,
) {
  const constraints =
    field.kind === "text"
      ? viewStateKey(field.maxLength, field.optional)
      : viewStateKey(
          ...field.choices.map(({ value, disabled }) =>
            viewStateKey(value, Boolean(disabled)),
          ),
        );
  return viewStateKey(id, field.kind, verb, field.initial, constraints);
}

function Section({
  section,
  edit,
  onEdit,
  editable,
  locked = false,
  visibilityConfirmNotice,
}: {
  section: SpaceSettingsSection;
  edit?: string;
  onEdit: (id?: string) => void;
  editable: boolean;
  locked?: boolean;
  visibilityConfirmNotice?: ReactNode;
}) {
  return (
    <Tray>
      <TrayHeader
        heading={section.title}
        icon={section.icon}
        actions={
          editable &&
          section.reset?.onReset &&
          !section.rows.every(atDefault) && (
            <Reset
              {...section.reset}
              disabled={locked || section.rows.some(({ id }) => id === edit)}
            />
          )
        }
      />
      <Card size="tight" className={css.rows}>
        {section.rows.map((row) => (
          <Fragment key={row.id}>
            <SettingsRow
              variant="profile"
              label={row.label}
              value={row.value}
              hint={
                edit === row.id && row.edit?.field.hint ? undefined : row.hint
              }
              saveState={row.saved ? "saved" : undefined}
              action={
                editable &&
                (row.action || row.edit || (row.reset && !atDefault(row))) ? (
                  <div className={css.rowActions}>
                    {row.action}
                    {!row.action && row.edit && edit !== row.id && (
                      <Button
                        variant="ghost"
                        size="page-action"
                        aria-label={row.edit.label}
                        disabled={locked}
                        onClick={() => {
                          if (!locked) onEdit(row.id);
                        }}
                      >
                        Edit
                      </Button>
                    )}
                    {!row.action &&
                      row.edit &&
                      edit === row.id &&
                      (!row.reset || atDefault(row)) && (
                        <span className={css.actionStrut} aria-hidden="true">
                          {"\u00a0"}
                        </span>
                      )}
                    {!atDefault(row) && (
                      <Reset
                        onReset={row.reset}
                        disabled={locked || edit === row.id}
                        label={
                          typeof row.label === "string" ? row.label : row.id
                        }
                      />
                    )}
                  </div>
                ) : undefined
              }
            />
            {editable && row.edit && edit === row.id && (
              <Editor
                key={editorKey(row.id, row.edit)}
                edit={row.edit}
                cancel={() => {
                  onEdit();
                }}
                locked={locked}
                confirmNotice={
                  row.id === "visibility" ? visibilityConfirmNotice : undefined
                }
              />
            )}
          </Fragment>
        ))}
      </Card>
    </Tray>
  );
}

/** Skeleton placeholder inside `SettingsLayout` while space settings load. */
export function SpaceSettingsLoading({ phone }: { phone: boolean }) {
  return (
    <SettingsLayout
      composition="shell"
      title="Space settings"
      compact={phone}
      className={css.page}
    >
      <div
        className={css.placeholder}
        aria-busy="true"
        role="status"
        aria-label="Loading space settings"
      >
        {[3, 2].map((rows, group) => (
          <Tray key={group}>
            <Skeleton className={css.placeholderTitle} />
            <Card size="tight" className={css.rows}>
              {Array.from({ length: rows }, (_, row) => (
                <div className={css.placeholderRow} key={row}>
                  <Skeleton className={css.placeholderLabel} />
                  <Skeleton className={css.placeholderLine} />
                </div>
              ))}
            </Card>
          </Tray>
        ))}
      </div>
    </SettingsLayout>
  );
}

export function SpaceSettingsView(props: SpaceSettingsViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const { navigation, namespace, spaceId, spaceSlug } = props;
  const params = { namespace, space: spaceSlug };
  if (
    !routeIsVisible(navigation, "space_settings") ||
    navigation.namespace !== namespace
  )
    return null;
  const allowed = allowedRouteHref(
    base,
    navigation,
    routePath("space_settings", params),
    "space_settings",
    { spaceId, params },
  );
  const directoryHref = allowedRouteHref(
    base,
    navigation,
    routePath("namespace", { namespace }),
    "namespace",
    { params: { namespace } },
  );
  if (!allowed || props.state === "no-access" || props.state === "unknown") {
    return (
      <AddressStateView
        state={props.state === "unknown" ? "unknown" : "no-access"}
        phone={props.phone}
        backLabel="Back to Spaces"
        backHref={directoryHref}
        onNavigate={navigation.onNavigate}
      />
    );
  }
  const overviewHref = allowedRouteHref(
    base,
    navigation,
    routePath("space", params),
    "space",
    { spaceId, params },
  );
  const editable =
    props.state === "ready" &&
    !props.notice &&
    !props.archive &&
    Boolean(navigation.permissions?.has("write_content"));
  const mayChangeArchive =
    props.state === "ready" &&
    !props.notice &&
    !!navigation.permissions?.has("write_content");
  const confirmation =
    mayChangeArchive && (editable || props.confirmation?.kind === "danger")
      ? props.confirmation
      : undefined;
  const generalRows = props.general.filter(
    ({ id }) =>
      isReleased("space_looks", navigation.released) ||
      (id !== "icon" && id !== "color"),
  );
  const accessList =
    !props.personal && props.access
      ? accessRows(props.organization, props.access, props.limitLineEnd)
      : undefined;
  const dangerRows = props.danger.map((row) =>
    row.id === "delete" && !props.archive
      ? { ...row, action: undefined, edit: undefined, reset: undefined }
      : row,
  );
  const editPending = Boolean(
    generalRows.some((row) => row.id === props.edit && row.edit?.pending) ||
    accessList?.some((row) => row.id === props.edit && row.edit?.pending) ||
    props.agents.some((row) => row.id === props.edit && row.edit?.pending) ||
    dangerRows.some((row) => row.id === props.edit && row.edit?.pending) ||
    (props.advanced &&
      ((props.edit === "agent-role" && props.advanced.agentRole.pending) ||
        (props.edit === "agent-approval" &&
          props.advanced.agentApproval?.pending) ||
        props.advanced.healthThresholds?.rows.some(
          (row) => row.id === props.edit && row.edit?.pending,
        ))),
  );
  const confirmationPending =
    confirmation?.kind === "action" && Boolean(confirmation.pending);
  const locked = Boolean(props.pending) || editPending || confirmationPending;
  const sections: readonly {
    section: SpaceSettingsSection;
    editable: boolean;
  }[] = [
    {
      section: {
        title: "General",
        icon: Settings2,
        rows: generalRows,
      },
      editable,
    },
    ...(accessList
      ? [
          {
            section: {
              title: "Access",
              icon: Shield,
              rows: accessList,
            },
            editable,
          },
        ]
      : []),
    { section: { title: "Agents", icon: Bot, rows: props.agents }, editable },
    {
      section: {
        title: "Danger zone",
        icon: Archive,
        rows: dangerRows,
      },
      editable: mayChangeArchive,
    },
  ];
  if (props.state === "loading") {
    return <SpaceSettingsLoading phone={props.phone} />;
  }
  return (
    <SettingsLayout
      key={viewStateKey(namespace, spaceId)}
      composition="shell"
      title="Space settings"
      compact={props.phone}
      className={css.page}
    >
      <>
        {props.spaceBanner}
        <SpaceNotice notice={props.notice} />
        {props.archive && (
          <Banner
            tone="neutral"
            title={props.archive.byline}
            titleElement="span"
            detail={props.archive.detail}
            actions={
              !props.phone &&
              mayChangeArchive &&
              props.archive.restore && (
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={props.archive.restore}
                >
                  Restore
                </Button>
              )
            }
          />
        )}
        {props.phone ? (
          <SettingsHandoff
            icon={Monitor}
            message="Space settings are available on a computer."
            backLabel={overviewHref ? "Back to Overview" : undefined}
            backHref={
              overviewHref && !navigation.onNavigate ? overviewHref : undefined
            }
            onBack={
              overviewHref
                ? () => {
                    if (navigation.onNavigate)
                      navigation.onNavigate(overviewHref);
                    else window.location.assign(overviewHref);
                  }
                : undefined
            }
          />
        ) : (
          <>
            {props.receipt && (
              <Banner
                tone="success"
                titleElement="span"
                title={props.receipt}
                role="status"
              />
            )}
            {props.refusal && (
              <Banner
                tone="warning"
                titleElement="span"
                title={props.refusal}
                role="alert"
              />
            )}
            {sections
              .filter(({ section }) => section.rows.length > 0)
              .map(({ section, editable }) => (
                <Section
                  key={section.title}
                  section={section}
                  edit={props.edit}
                  onEdit={props.onEdit}
                  editable={editable}
                  locked={locked}
                  visibilityConfirmNotice={props.visibilityConfirmNotice}
                />
              ))}
            {(props.advanced || filled(props.spaceAdvancedSettings)) && (
              <Disclosure
                open={props.advancedOpen}
                onOpenChange={props.onAdvanced}
              >
                <DisclosureTrigger variant="row">Advanced</DisclosureTrigger>
                <DisclosurePanel>
                  <div className={css.advanced}>
                    {advancedSections(props.advanced, props.personal, locked)
                      .filter((section) => section.rows.length > 0)
                      .map((section) => (
                        <Section
                          key={section.title}
                          section={section}
                          edit={props.edit}
                          onEdit={props.onEdit}
                          editable={editable}
                          locked={locked}
                        />
                      ))}
                    {props.spaceAdvancedSettings}
                  </div>
                </DisclosurePanel>
              </Disclosure>
            )}
            <ConfirmDialogPresence
              selection={
                confirmation?.kind === "danger"
                  ? confirmation.dialog
                  : undefined
              }
              presentation={(dialog) => dialog.presentation}
            >
              {(dialog, presence) => (
                <ConfirmDialog
                  {...dialog}
                  {...presence}
                  onOpenChange={(open) => {
                    if (!open) props.onCloseConfirmation();
                  }}
                  onOpenChangeComplete={(open) => {
                    dialog.onOpenChangeComplete?.(open);
                    presence.onOpenChangeComplete(open);
                  }}
                />
              )}
            </ConfirmDialogPresence>
            {confirmation?.kind === "action" && (
              <ActionDialog
                title={confirmation.title}
                backLabel="Back to space settings"
                description={confirmation.description}
                phone={false}
                onClose={() => {
                  if (!confirmation.pending) props.onCloseConfirmation();
                }}
                actions={
                  <>
                    <Button
                      size="page-action"
                      disabled={confirmation.pending}
                      onClick={props.onCloseConfirmation}
                    >
                      {confirmation.cancelLabel ?? "Keep it as it is"}
                    </Button>
                    <Button
                      variant="primary"
                      size="page-action"
                      loading={confirmation.pending}
                      loadingLabel={confirmation.label}
                      onClick={() => {
                        if (!confirmation.pending) confirmation.onConfirm();
                      }}
                    >
                      {confirmation.label}
                    </Button>
                  </>
                }
              >
                {(confirmation.error || confirmation.children) && (
                  <div
                    className={css.confirmationBody}
                    data-follows={confirmation.description ? "" : undefined}
                  >
                    {confirmation.error && (
                      <Notice tone="danger" role="alert">
                        {confirmation.error}
                      </Notice>
                    )}
                    {confirmation.children}
                  </div>
                )}
              </ActionDialog>
            )}
          </>
        )}
      </>
    </SettingsLayout>
  );
}

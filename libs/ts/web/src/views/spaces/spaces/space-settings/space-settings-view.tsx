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
import { OutcomeLine } from "@lorebay/ui/outcome-line";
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
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import { Input } from "@lorebay/ui/input";
import { Meter, MeterIndicator, MeterTrack } from "@lorebay/ui/meter";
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
import { SettingsLayout, SettingsPhoneRow } from "@lorebay/ui/settings-layout";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Spinner } from "@lorebay/ui/spinner";
import { Tray, TrayHeader } from "@lorebay/ui/tray";
import { VendorMark } from "@lorebay/ui/vendor-mark";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Archive,
  ArrowLeft,
  Bot,
  Globe2,
  LockKeyhole,
  Plug,
  Settings2,
  Shield,
  SlidersHorizontal,
  Target,
  type LucideIcon,
} from "lucide-react";
import {
  Fragment,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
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

export function ToolName({
  tool,
  children,
}: {
  tool: string;
  children: string;
}) {
  return (
    <span className={css.tool}>
      <VendorMark
        vendor={tool}
        kind="tool"
        tone="brand"
        fallback={<Icon icon={Plug} className={css.toolFallback} />}
      />
      <bdi>{children}</bdi>
    </span>
  );
}

type Choice = {
  value: string;
  description?: ReactNode;
  icon?: LucideIcon;
  /** An agent tool's code or name, to draw its mark beside the value. */
  tool?: string;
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
      validate?: (value: string) => string | undefined;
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
export function SpaceExportProgress({
  done,
  total,
  label,
  meterLabel,
}: {
  done?: number;
  total?: number;
  label: string;
  meterLabel: string;
}) {
  const counted = total !== undefined && total > 0 && done !== undefined;
  const current = counted ? Math.min(Math.max(done, 0), total) : 0;
  return (
    <div className={css.exportProgress}>
      <span className={css.exportStatus}>
        {!counted && <Spinner aria-hidden="true" />}
        <span>{label}</span>
      </span>
      {counted && (
        <Meter
          value={current}
          min={0}
          max={total}
          presentation="compact"
          aria-label={meterLabel}
          className={css.exportMeter}
        >
          <MeterTrack>
            <MeterIndicator />
          </MeterTrack>
        </Meter>
      )}
    </div>
  );
}

export type SpaceSettingsConfirmation =
  | { kind: "danger"; dialog: ConfirmDialogProps; dialogKey?: number }
  | ((
      | { kind: "action"; intent?: "export" }
      | { kind: "visibility"; value: "Open" | "Private" }
    ) & {
      title: string;
      description: ReactNode;
      children?: ReactNode;
      label: string;
      /** `null` leaves the confirming button alone. */
      cancelLabel?: string | null;
      /** The dialog's one filled button is in its content, so confirming isn't. */
      quiet?: boolean;
      /** What a check found, said under the content. */
      status?: string;
      onConfirm: () => void;
      pending?: boolean;
      error?: string;
    });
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
  held?: boolean;
  pending?: boolean;
  general: readonly SpaceSetting[];
  access?: {
    visibility: "Open" | "Private";
    saved?: boolean;
    error?: string;
    pending?: boolean;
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
  initialPhoneSection?: "general" | "access" | "agents" | "danger" | "advanced";
};

type PhoneSection = NonNullable<SpaceSettingsViewProps["initialPhoneSection"]>;

export function SpaceAddress({ address }: { address: string }) {
  return (
    <bdi className={css.address}>
      {address.split(/(?<=[/.])/u).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </bdi>
  );
}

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
  joinCode?: {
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
  const rows = [role, ...(!personal && approval ? [approval] : [])];
  if (settings.joinCode) {
    rows.push({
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
    });
  }
  return rows;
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
  onlyOpen: boolean,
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
      saved: access.saved,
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
        error: access.error,
        pending: access.pending,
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
              disabled: onlyOpen || Boolean(access.privateLimit),
            },
          ],
        },
        onSave: (value) =>
          value === "Open" ||
          (value === "Private" && !onlyOpen && !access.privateLimit)
            ? save(value)
            : access.privateLimit?.line,
      },
    },
    ...(access.rows ?? []).map((row) =>
      onlyOpen
        ? { ...row, edit: undefined, action: undefined, reset: undefined }
        : row,
    ),
  ];
}

function Editor({
  edit,
  cancel,
  confirmNotice,
  saveRef,
  locked = false,
}: {
  edit: NonNullable<SpaceSetting["edit"]>;
  cancel: () => void;
  confirmNotice?: ReactNode;
  saveRef?: RefObject<HTMLButtonElement | null>;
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
  const liveError =
    field.kind === "text" && field.validate
      ? field.validate(value.trim())
      : undefined;
  const shownError = error ?? liveError;
  const id = useId();
  let input: ReactNode;
  if (field.kind === "text") {
    input = (
      <Field invalid={!!shownError}>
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
        {shownError && <FieldError>{shownError}</FieldError>}
      </Field>
    );
  } else if (field.kind === "select") {
    const chosen = field.choices.find((choice) => choice.value === value);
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
          <SelectTrigger id={id} wrap>
            <SelectValue placeholder={field.label}>
              {chosen?.tool ? (
                <ToolName tool={chosen.tool}>{chosen.value}</ToolName>
              ) : undefined}
            </SelectValue>
          </SelectTrigger>
          <SelectContent wrap>
            <SelectList>
              {field.choices.map(({ value, tool, disabled }) => (
                <SelectItem key={value} value={value} disabled={disabled}>
                  {tool ? <ToolName tool={tool}>{value}</ToolName> : value}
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
      ? !liveError && (value.trim() !== "" || field.optional)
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
          ref={saveRef}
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
  visibilityRow,
  visibilitySave,
  hideHeading = false,
}: {
  section: SpaceSettingsSection;
  edit?: string;
  onEdit: (id?: string) => void;
  editable: boolean;
  locked?: boolean;
  visibilityConfirmNotice?: ReactNode;
  visibilityRow?: RefObject<HTMLDivElement | null>;
  visibilitySave?: RefObject<HTMLButtonElement | null>;
  hideHeading?: boolean;
}) {
  const resetAction = editable &&
    section.reset?.onReset &&
    !section.rows.every(atDefault) && (
      <Reset
        {...section.reset}
        disabled={locked || section.rows.some(({ id }) => id === edit)}
      />
    );
  return (
    <Tray>
      {hideHeading ? (
        resetAction && <div className={css.sectionAction}>{resetAction}</div>
      ) : (
        <TrayHeader
          heading={section.title}
          icon={section.icon}
          actions={resetAction}
        />
      )}
      <Card size="tight" className={css.rows}>
        {section.rows.map((row) => (
          <Fragment key={row.id}>
            <SettingsRow
              ref={row.id === "visibility" ? visibilityRow : undefined}
              tabIndex={row.id === "visibility" ? -1 : undefined}
              variant="profile"
              stackValue={row.id === "export"}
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
                saveRef={row.id === "visibility" ? visibilitySave : undefined}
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
        {phone ? (
          <Card size="tight" className={css.phoneIndex}>
            {Array.from({ length: 4 }, (_, row) => (
              <div className={css.phonePlaceholderRow} key={row}>
                <Skeleton shape="circle" className={css.phonePlaceholderIcon} />
                <Skeleton className={css.placeholderLabel} />
              </div>
            ))}
          </Card>
        ) : (
          [3, 2].map((rows, group) => (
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
          ))
        )}
      </div>
    </SettingsLayout>
  );
}

function CheckStatus({ message }: { message?: string }) {
  const line = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // The button is pinned below the dialog's scrolling body, which may hide the answer.
    line.current?.scrollIntoView({ block: "nearest" });
  }, [message]);
  return (
    <OutcomeLine
      ref={line}
      outcome={message ? { kind: "pending", message } : undefined}
    />
  );
}

export function SpaceSettingsView(props: SpaceSettingsViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const [phoneSection, setPhoneSection] = useState<PhoneSection | undefined>(
    props.initialPhoneSection,
  );
  const indexRef = useRef<HTMLDivElement>(null);
  const returnFocus = useRef<PhoneSection | undefined>(undefined);
  const visibilityRow = useRef<HTMLDivElement>(null);
  const visibilitySave = useRef<HTMLButtonElement>(null);
  const visibilityConfirming = props.confirmation?.kind === "visibility";
  const wasConfirming = useRef(false);
  const visibilitySaved = props.access?.saved;
  useLayoutEffect(() => {
    const dismissed = wasConfirming.current && !visibilityConfirming;
    wasConfirming.current = visibilityConfirming;
    const target =
      dismissed && props.edit === "visibility"
        ? visibilitySave.current
        : visibilitySaved && props.edit !== "visibility"
          ? visibilityRow.current
          : null;
    if (!target) return;
    // Let the confirmation release its focus scope before focusing the setting.
    const frame = requestAnimationFrame(() => {
      target.focus({ preventScroll: true });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [visibilityConfirming, visibilitySaved, props.edit]);
  useLayoutEffect(() => {
    if (!props.phone || phoneSection !== undefined || !returnFocus.current)
      return;
    const section = returnFocus.current;
    returnFocus.current = undefined;
    indexRef.current
      ?.querySelector<HTMLElement>(`[data-phone-section="${section}"]`)
      ?.focus({ preventScroll: true });
  }, [phoneSection, props.phone]);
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
  const ready = props.state === "ready" && !props.notice;
  const readyToWrite =
    ready && Boolean(navigation.permissions?.has("write_content"));
  const mayChangeArchive = readyToWrite && !props.held;
  const mayArchive = readyToWrite && !props.archive;
  const mayDelete = readyToWrite && Boolean(props.archive);
  const mayExport = ready;
  const editable = mayChangeArchive && !props.archive;
  const mayOpenHeld =
    readyToWrite &&
    !props.archive &&
    !props.personal &&
    props.held === true &&
    props.access?.visibility === "Private";
  const confirmation =
    editable ||
    ((mayArchive || mayChangeArchive || mayDelete) &&
      props.confirmation?.kind === "danger") ||
    (mayExport &&
      props.confirmation?.kind === "action" &&
      props.confirmation.intent === "export") ||
    (mayOpenHeld &&
      props.confirmation?.kind === "visibility" &&
      props.confirmation.value === "Open")
      ? props.confirmation
      : undefined;
  const generalRows = props.general.filter(
    ({ id }) =>
      isReleased("space_looks", navigation.released) ||
      (id !== "icon" && id !== "color"),
  );
  const accessList =
    !props.personal && props.access
      ? accessRows(
          props.organization,
          props.access,
          props.limitLineEnd,
          mayOpenHeld,
        )
      : undefined;
  const dangerRows = props.danger.map((row) =>
    (
      row.id === "delete"
        ? mayDelete
        : row.id === "archive"
          ? mayArchive
          : row.id === "export"
            ? mayExport
            : mayChangeArchive
    )
      ? row
      : { ...row, action: undefined, edit: undefined, reset: undefined },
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
  const confirmationPresentation = (dialog: ConfirmDialogProps) =>
    props.phone ? "full" : dialog.presentation;
  const actionConfirmation =
    confirmation?.kind === "danger" ? undefined : confirmation;
  const confirmationPending =
    confirmation?.kind === "danger"
      ? Boolean(confirmation.dialog.confirmLoading)
      : Boolean(actionConfirmation?.pending);
  const locked = Boolean(props.pending) || editPending || confirmationPending;
  const sections: readonly {
    id: Exclude<PhoneSection, "advanced">;
    section: SpaceSettingsSection;
    editable: boolean;
  }[] = [
    {
      id: "general",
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
            id: "access" as const,
            section: {
              title: "Access",
              icon: Shield,
              rows: accessList,
            },
            editable: editable || mayOpenHeld,
          },
        ]
      : []),
    {
      id: "agents",
      section: { title: "Agents", icon: Bot, rows: props.agents },
      editable,
    },
    {
      id: "danger",
      section: {
        title: "Danger zone",
        icon: Archive,
        rows: dangerRows,
      },
      editable:
        readyToWrite ||
        (mayExport && dangerRows.some((row) => row.id === "export")),
    },
  ];
  if (props.state === "loading") {
    return <SpaceSettingsLoading phone={props.phone} />;
  }
  const showAdvanced =
    Boolean(props.advanced) || filled(props.spaceAdvancedSettings);
  const advancedItems = advancedSections(
    props.advanced,
    props.personal,
    locked,
  ).filter((section) => section.rows.length > 0);
  const phoneSections: { id: PhoneSection; title: string; icon: LucideIcon }[] =
    sections
      .filter(({ section }) => section.rows.length > 0)
      .map(({ id, section }) => ({
        id,
        title: section.title,
        icon: section.icon,
      }));
  if (showAdvanced)
    phoneSections.push({
      id: "advanced",
      title: "Advanced",
      icon: SlidersHorizontal,
    });
  const activePhoneSection =
    phoneSection === "advanced"
      ? showAdvanced
        ? "advanced"
        : undefined
      : phoneSection &&
          sections.some(
            ({ id, section }) => id === phoneSection && section.rows.length > 0,
          )
        ? phoneSection
        : undefined;
  const activePhone =
    activePhoneSection && activePhoneSection !== "advanced"
      ? sections.find(({ id }) => id === activePhoneSection)
      : undefined;
  const phoneTitle =
    activePhoneSection === "advanced"
      ? "Advanced"
      : activePhone
        ? activePhone.section.title
        : "Space settings";
  const sectionBack = activePhoneSection ? (
    <IconButton
      label="Back"
      icon={ArrowLeft}
      onClick={() => {
        returnFocus.current = activePhoneSection;
        setPhoneSection(undefined);
      }}
    />
  ) : undefined;
  return (
    <SettingsLayout
      key={viewStateKey(namespace, spaceId)}
      composition="shell"
      title={props.phone ? phoneTitle : "Space settings"}
      compact={props.phone}
      back={props.phone ? sectionBack : undefined}
      className={css.page}
    >
      <>
        {props.spaceBanner}
        {!props.notice && <FrameOfflineNotice />}
        <SpaceNotice notice={props.notice} />
        {props.archive && (
          <Banner
            tone="neutral"
            title={props.archive.byline}
            titleElement="span"
            detail={props.archive.detail}
            actions={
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
        {props.phone ? (
          activePhoneSection ? (
            activePhoneSection === "advanced" ? (
              <div className={css.phoneSection}>
                {advancedItems.map((section) => (
                  <Section
                    key={section.title}
                    section={section}
                    edit={props.edit}
                    onEdit={props.onEdit}
                    editable={editable}
                    locked={locked}
                    hideHeading
                  />
                ))}
                {props.spaceAdvancedSettings}
              </div>
            ) : (
              activePhone && (
                <div className={css.phoneSection}>
                  <Section
                    key={activePhone.section.title}
                    section={activePhone.section}
                    edit={props.edit}
                    onEdit={props.onEdit}
                    editable={activePhone.editable}
                    locked={locked}
                    visibilityConfirmNotice={props.visibilityConfirmNotice}
                    visibilityRow={visibilityRow}
                    visibilitySave={visibilitySave}
                    hideHeading
                  />
                </div>
              )
            )
          ) : (
            <div ref={indexRef}>
              <Card size="tight" className={css.phoneIndex}>
                {phoneSections.map(({ id, title, icon }) => (
                  <SettingsPhoneRow
                    key={id}
                    data-phone-section={id}
                    label={title}
                    leading={<Icon icon={icon} />}
                    onClick={() => {
                      setPhoneSection(id);
                    }}
                  />
                ))}
              </Card>
            </div>
          )
        ) : (
          <>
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
                  visibilityRow={visibilityRow}
                  visibilitySave={visibilitySave}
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
          </>
        )}
        <ConfirmDialogPresence
          selection={confirmation?.kind === "danger" ? confirmation : undefined}
          presentation={({ dialog }) => confirmationPresentation(dialog)}
        >
          {({ dialog, dialogKey }, presence) => (
            <ConfirmDialog
              key={dialogKey}
              {...dialog}
              {...presence}
              presentation={confirmationPresentation(dialog)}
              onOpenChange={(open, details) => {
                if (!presence.open) {
                  details.cancel();
                  return;
                }
                dialog.onOpenChange?.(open, details);
                if (!open && !details.canceled) props.onCloseConfirmation();
              }}
              onOpenChangeComplete={(open) => {
                dialog.onOpenChangeComplete?.(open);
                presence.onOpenChangeComplete(open);
              }}
            />
          )}
        </ConfirmDialogPresence>
        {actionConfirmation && (
          <ActionDialog
            title={actionConfirmation.title}
            backLabel="Back to space settings"
            description={actionConfirmation.description}
            phone={props.phone}
            full
            onClose={() => {
              if (!actionConfirmation.pending) props.onCloseConfirmation();
            }}
            actions={
              <>
                {actionConfirmation.cancelLabel !== null && (
                  <Button
                    size="page-action"
                    disabled={actionConfirmation.pending}
                    onClick={props.onCloseConfirmation}
                  >
                    {actionConfirmation.cancelLabel ?? "Keep it as it is"}
                  </Button>
                )}
                <Button
                  variant={actionConfirmation.quiet ? "secondary" : "primary"}
                  size="page-action"
                  loading={actionConfirmation.pending}
                  loadingLabel={actionConfirmation.label}
                  onClick={() => {
                    if (!actionConfirmation.pending)
                      actionConfirmation.onConfirm();
                  }}
                >
                  {actionConfirmation.label}
                </Button>
              </>
            }
          >
            {(actionConfirmation.error || actionConfirmation.children) && (
              <div
                className={css.confirmationBody}
                data-follows={actionConfirmation.description ? "" : undefined}
              >
                {actionConfirmation.error && (
                  <Notice tone="danger" role="alert">
                    {actionConfirmation.error}
                  </Notice>
                )}
                {actionConfirmation.children}
                <CheckStatus message={actionConfirmation.status} />
              </div>
            )}
          </ActionDialog>
        )}
      </>
    </SettingsLayout>
  );
}

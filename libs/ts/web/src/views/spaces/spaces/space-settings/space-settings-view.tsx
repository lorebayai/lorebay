"use client";

import { useTranslations } from "#translator";
import { archiveEffect } from "../space-archive-words";
import type { Translate } from "@lorebay/ui/messages";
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
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { useScalarLimit } from "@lorebay/ui/format";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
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
import { SettingsLayout, SettingsPhoneRow } from "@lorebay/ui/settings-layout";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { VendorMark } from "@lorebay/ui/vendor-mark";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Archive,
  ArrowLeft,
  ChevronLeft,
  Globe2,
  LockKeyhole,
  MessageSquareText,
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
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { ExportRowFrame } from "../../../export/export-row";
import { filled } from "../../../../slots";
import { spaceRoleName } from "../members/members-model";
import { SpaceNotice, type SpaceNoticeData } from "../space-notice";
import { SpaceSettingsLoading } from "./space-settings-loading";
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
  label?: string;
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
      dir?: "auto" | "ltr";
      maxLength?: number;
      optional?: boolean;
      validate?: (value: string) => string | undefined;
    }
  | {
      kind: "radio" | "cards" | "select";
      label: string;
      initial: string;
      /** Display-only label/mark for an initial value filtered out of selectable choices. */
      initialChoice?: Pick<Choice, "value" | "label" | "tool">;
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
    /** Optional dialog title when the button's accessible name differs from the question shown inside the sheet. */
    title?: string;
    field: SpaceSettingEditor;
    onSave: (value: string) => string | undefined;
    verb?: string;
    error?: string;
    pending?: boolean;
  };
};

export type SpaceSettingsSectionId =
  | "identity"
  | "access"
  | "join-prompt"
  | "goal-limits"
  | "advanced"
  | "end-space";

type CardGroup = {
  id: string;
  title?: string;
  rows: readonly SpaceSetting[];
  reset?: { label: string; onReset?: () => void };
};

export type SpaceSettingsConfirmation =
  | { kind: "danger"; dialog: ConfirmDialogProps; dialogKey?: number }
  | ((
      | { kind: "action"; intent?: "export" }
      | { kind: "visibility"; value: "Open" | "Private" }
    ) & {
      title: ReactNode;
      description: ReactNode;
      children?: ReactNode;
      /** Left out, the dialog has no confirming button. */
      label?: string;
      /** `null` leaves the confirming button alone. */
      cancelLabel?: string | null;
      /** The dialog's one filled button is in its content, so confirming isn't. */
      quiet?: boolean;
      onConfirm?: () => void;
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
  archive?: { byline?: ReactNode; detail?: ReactNode; restore?: () => void };
  receipt?: string;
  refusal?: string;
  spaceBanner?: ReactNode;
  spaceAdvancedSettings?: ReactNode;
  visibilityConfirmNotice?: ReactNode;
  limitLineEnd?: ReactNode;
  initialPhoneSection?: SpaceSettingsSectionId;
};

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
    value: "join" | "ok";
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
const lookIds = new Set(["icon", "color", "look"]);

function atDefault({ value, defaultValue }: SpaceSetting) {
  return defaultValue !== undefined && value === defaultValue;
}

function withoutEdits(row: SpaceSetting): SpaceSetting {
  return { ...row, action: undefined, edit: undefined, reset: undefined };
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
  const t = useTranslations();
  return (
    onReset && (
      <Button
        size={size}
        variant="ghost"
        aria-label={label}
        disabled={disabled}
        focusableWhenDisabled
        onClick={onReset}
      >
        {t("web.spaceManage.spaceSettings.reset")}
      </Button>
    )
  );
}

function roleBehavior(t: Translate, role: string): string {
  return role === "Viewer" || role === "viewer"
    ? t("web.spaceManage.spaceSettings.behaviorViewer")
    : role === "Admin" || role === "admin"
      ? t("web.spaceManage.spaceSettings.behaviorAdmin")
      : t("web.spaceManage.spaceSettings.behaviorContributor");
}

function buildAgentRoleRow(
  t: Translate,
  setting: SpaceAdvancedSettings["agentRole"],
  editable: boolean,
): SpaceSetting {
  const shown = (value: string) => roleBehavior(t, value);
  const shownDefault = shown(setting.defaultValue);
  const row: SpaceSetting = {
    id: "agent-role",
    label: t("web.spaceManage.spaceSettings.newAgentsCan"),
    value: shown(setting.value),
    saved: setting.saved,
    reset: setting.onReset,
    defaultValue: shownDefault,
    edit: setting.onSave && {
      label: t("web.spaceManage.spaceSettings.editNewAgentsCan"),
      field: {
        kind: "radio",
        label: t("web.spaceManage.spaceSettings.newAgentsCan"),
        initial: setting.value,
        hint: t("web.spaceManage.spaceSettings.newAgentsCanNote"),
        choices: [
          {
            value: "Contributor",
            label: roleBehavior(t, "Contributor"),
            description: spaceRoleName(t, "contributor"),
          },
          {
            value: "Viewer",
            label: roleBehavior(t, "Viewer"),
            description: spaceRoleName(t, "viewer"),
          },
        ],
      },
      onSave: setting.onSave,
      error: setting.error,
      pending: setting.pending,
    },
  };
  return editable ? row : withoutEdits(row);
}

function buildAgentApprovalRow(
  t: Translate,
  setting: NonNullable<SpaceAdvancedSettings["agentApproval"]>,
  editable: boolean,
): SpaceSetting {
  const rowValue = (value: string) =>
    value === "ok"
      ? t("web.spaceManage.spaceSettings.agentApprovalOk")
      : t("web.spaceManage.spaceSettings.agentApprovalJoin");
  const sheetLabel = (value: string) =>
    value === "ok"
      ? t("web.spaceManage.spaceSettings.agentApprovalOkSheet")
      : t("web.spaceManage.spaceSettings.agentApprovalJoinSheet");
  const shownDefault = rowValue(setting.defaultValue);
  const row: SpaceSetting = {
    id: "agent-approval",
    label: t("web.spaceManage.spaceSettings.newAgentsWait"),
    value: rowValue(setting.value),
    saved: setting.saved,
    reset: setting.onReset,
    defaultValue: shownDefault,
    edit: setting.onSave && {
      label: t("web.spaceManage.spaceSettings.editNewAgentsWait"),
      field: {
        kind: "radio",
        label: t("web.spaceManage.spaceSettings.newAgentsWait"),
        initial: setting.value,
        choices: [
          { value: "join", label: sheetLabel("join") },
          { value: "ok", label: sheetLabel("ok") },
        ],
      },
      onSave: setting.onSave,
      error: setting.error,
      pending: setting.pending,
    },
  };
  return editable ? row : withoutEdits(row);
}

function buildJoinCodeRow(
  t: Translate,
  joinCode: NonNullable<SpaceAdvancedSettings["joinCode"]>,
  editable: boolean,
  locked: boolean,
): SpaceSetting {
  return {
    id: "join-code",
    label: t("web.spaceManage.spaceSettings.joinCode"),
    value: joinCode.value,
    saved: joinCode.saved,
    reset: editable ? joinCode.onReset : undefined,
    defaultValue: joinCode.defaultValue,
    action: editable && joinCode.onReissue && (
      <Button
        variant="ghost"
        size="page-action"
        disabled={locked}
        onClick={joinCode.onReissue}
      >
        {t("web.spaceManage.spaceSettings.makeNewJoinCode")}
      </Button>
    ),
  };
}

function visibilityRow(
  t: Translate,
  organization: string,
  access: NonNullable<SpaceSettingsViewProps["access"]>,
  limitLineEnd: ReactNode,
  onlyOpen: boolean,
  editable: boolean,
): SpaceSetting {
  const descriptions = {
    Open: t.rich("web.spaceManage.spaceSettings.openDescription", {
      organization,
      bdi: (chunks) => <bdi>{chunks}</bdi>,
    }),
    Private: t("web.spaceManage.spaceSettings.privateDescription"),
  };
  const save = editable ? access.onSave : undefined;
  return {
    id: "visibility",
    saved: access.saved,
    label: t("web.spaceManage.spaceSettings.whoCanFind"),
    value:
      access.visibility === "Private"
        ? t("web.spaceManage.spaceSettings.privateRowValue")
        : t.rich("web.spaceManage.spaceSettings.openRowValue", {
            organization,
            bdi: (chunks) => <bdi>{chunks}</bdi>,
          }),
    hint: access.privateLimit && (
      <>
        {access.privateLimit.line}
        {filled(limitLineEnd) && " "}
        {limitLineEnd}
      </>
    ),
    edit: save && {
      label: t("web.spaceManage.spaceSettings.editWhoCanFind"),
      error: access.error,
      pending: access.pending,
      field: {
        kind: "cards",
        label: t("web.spaceManage.spaceSettings.whoCanFind"),
        initial: access.visibility,
        choices: [
          {
            value: "Open",
            label: t("web.spaceManage.spaceSettings.visibilityOpen"),
            icon: Globe2,
            description: descriptions.Open,
          },
          {
            value: "Private",
            label: t("web.spaceManage.spaceSettings.visibilityPrivate"),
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
  };
}

function goalLimitRows(
  t: Translate,
  settings: NonNullable<SpaceAdvancedSettings["healthThresholds"]>,
  editable: boolean,
): SpaceSetting[] {
  return settings.rows.map((row) => {
    const withDefault: SpaceSetting = {
      ...row,
      hint: (
        <>
          {row.hint}
          {row.hint && separator}
          {t("web.spaceManage.spaceSettings.defaultHint", {
            value: row.defaultValue,
          })}
        </>
      ),
    };
    return editable ? withDefault : withoutEdits(withDefault);
  });
}

function rowEditable(
  rowId: string,
  gates: {
    editable: boolean;
    mayOpenHeld: boolean;
    mayExport: boolean;
    mayArchive: boolean;
    mayDelete: boolean;
    mayChangeArchive: boolean;
  },
) {
  if (rowId === "visibility") return gates.editable || gates.mayOpenHeld;
  if (rowId === "goal-limits" || rowId === "advanced" || rowId === "end-space")
    return true;
  if (rowId === "export") return gates.mayExport;
  if (rowId === "archive") return gates.mayArchive;
  if (rowId === "delete") return gates.mayDelete;
  if (rowId === "join") return gates.editable;
  return gates.editable;
}

function canActivateOnPhone(row: SpaceSetting, editable: boolean) {
  if (!editable || !row.edit || row.action) return false;
  if (
    row.id === "export" ||
    row.id === "join" ||
    row.id === "join-code" ||
    row.id === "guidance" ||
    row.id === "archive" ||
    row.id === "delete" ||
    row.id === "echo"
  ) {
    return false;
  }
  // Connected tool renders a "Show message" button inside `value`; nesting <button> fails accessibility.
  if (
    row.id === "tool" &&
    typeof row.value !== "string" &&
    typeof row.value !== "number"
  ) {
    return false;
  }
  return true;
}

function EditorDialog({
  row,
  edit,
  phone,
  onClose,
  confirmNotice,
  locked,
  readOnly,
  finalFocus,
}: {
  row: SpaceSetting;
  edit: NonNullable<SpaceSetting["edit"]>;
  phone: boolean;
  onClose: () => void;
  confirmNotice?: ReactNode;
  locked: boolean;
  readOnly: boolean;
  finalFocus?: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const {
    field,
    onSave,
    verb = t("web.spaceManage.spaceSettings.save"),
    pending = false,
  } = edit;
  const busy = pending || locked;
  const changesBlocked = busy || readOnly;
  const [value, setValue] = useState(field.initial);
  const [dirty, setDirty] = useState(false);
  const [prevInitial, setPrevInitial] = useState(field.initial);
  if (field.initial !== prevInitial) {
    setPrevInitial(field.initial);
    if (!dirty) setValue(field.initial);
  }
  const [error, setError] = useState(edit.error);
  function changeValue(next: string) {
    setValue(next);
    setDirty(true);
    setError(undefined);
  }
  const { composition, limitChange } = useScalarLimit(
    value,
    field.kind === "text" ? field.maxLength : undefined,
    changeValue,
  );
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
  const formId = useId();
  const canSave =
    field.kind === "text"
      ? !liveError && (value.trim() !== "" || field.optional)
      : field.choices.some(
          (choice) => choice.value === value && !choice.disabled,
        );

  function submit() {
    if (changesBlocked || !canSave) return;
    const message = onSave(value.trim());
    if (message) setError(message);
  }

  let input: ReactNode;
  if (field.kind === "text") {
    input = (
      <Field invalid={!!shownError}>
        <VisuallyHidden>
          <FieldLabel htmlFor={id}>{field.label}</FieldLabel>
        </VisuallyHidden>
        <Input
          dir={field.dir}
          id={id}
          value={value}
          {...composition}
          disabled={busy}
          readOnly={readOnly}
          onChange={(event) => {
            changeValue(limitChange(event.currentTarget.value));
          }}
        />
        {field.hint && <FieldDescription>{field.hint}</FieldDescription>}
        {shownError && <FieldError>{shownError}</FieldError>}
      </Field>
    );
  } else if (field.kind === "select") {
    const chosen =
      field.choices.find((choice) => choice.value === value) ??
      (field.initialChoice?.value === value ? field.initialChoice : undefined);
    input = (
      <Field invalid={!!error}>
        <VisuallyHidden>
          <FieldLabel htmlFor={id}>{field.label}</FieldLabel>
        </VisuallyHidden>
        <Select
          value={value || null}
          disabled={changesBlocked}
          onValueChange={(next) => {
            setValue(next ?? "");
            setDirty(true);
            setError(undefined);
          }}
        >
          <SelectTrigger id={id} wrap>
            <SelectValue placeholder={field.label}>
              {chosen ? (
                chosen.tool ? (
                  <ToolName tool={chosen.tool}>
                    {chosen.label ?? chosen.value}
                  </ToolName>
                ) : (
                  (chosen.label ?? chosen.value)
                )
              ) : undefined}
            </SelectValue>
          </SelectTrigger>
          <SelectContent wrap>
            <SelectList>
              {field.choices.map(({ value, label, tool, disabled }) => (
                <SelectItem
                  key={value}
                  value={value}
                  label={label ?? value}
                  disabled={disabled}
                >
                  {tool ? (
                    <ToolName tool={tool}>{label ?? value}</ToolName>
                  ) : (
                    (label ?? value)
                  )}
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
            setDirty(true);
            setError(undefined);
          }}
        >
          {field.choices.map(
            ({ value, label, description, icon, disabled }) => (
              <RadioOption
                key={value}
                value={value}
                label={label ?? value}
                description={description}
                icon={icon}
                disabled={changesBlocked || disabled}
              />
            ),
          )}
        </RadioGroup>
        {field.hint}
      </>
    );
  }

  const notice =
    error && field.kind !== "text" && field.kind !== "select" ? (
      <Notice tone="danger" role="alert">
        {error}
      </Notice>
    ) : field.initial === "Open" && value === "Private" ? (
      confirmNotice
    ) : undefined;

  const secondaryAction =
    phone && row.reset && !atDefault(row) && !readOnly ? (
      <Reset
        onReset={row.reset}
        disabled={busy}
        label={t("web.spaceManage.spaceSettings.resetLabel", {
          label: typeof row.label === "string" ? row.label : row.id,
        })}
      />
    ) : undefined;

  return (
    <ConfirmDialog
      open
      role="dialog"
      width="question"
      presentation={phone ? "sheet" : "dialog"}
      title={edit.title ?? edit.label}
      cancelLabel={t("web.spaceManage.spaceSettings.cancel")}
      confirmLabel={verb}
      confirmDisabled={changesBlocked || !canSave}
      confirmLoading={pending}
      confirmLoadingLabel={verb}
      dismissible={!busy}
      keepOnOutsidePress={dirty}
      notice={notice}
      secondaryAction={secondaryAction}
      finalFocus={finalFocus}
      onOpenChange={(open, details) => {
        if (open || busy) return;
        if (details.returnValue !== "confirm") {
          onClose();
          return;
        }
        details.cancel();
        submit();
      }}
    >
      <form
        noValidate
        id={formId}
        className={css.sheetForm}
        aria-label={edit.title ?? edit.label}
        onSubmit={(event) => {
          event.preventDefault();
          submit();
        }}
      >
        {input}
      </form>
    </ConfirmDialog>
  );
}

function editorKey(id: string, { field }: NonNullable<SpaceSetting["edit"]>) {
  const constraints =
    field.kind === "text"
      ? viewStateKey(field.maxLength, field.optional)
      : viewStateKey(
          ...field.choices.map(({ value, disabled }) =>
            viewStateKey(value, Boolean(disabled)),
          ),
        );
  // Keep an in-progress tool selection across delayed copy saves; remount other fields on server updates.
  return id === "tool"
    ? viewStateKey(id, field.kind, constraints)
    : viewStateKey(id, field.kind, field.initial, constraints);
}

function SettingsCard({
  group,
  edit,
  onEdit,
  gates,
  locked = false,
  compact = false,
  hideHeading = false,
  registerTrigger,
}: {
  group: CardGroup;
  edit?: string;
  onEdit: (id?: string) => void;
  gates: {
    editable: boolean;
    mayOpenHeld: boolean;
    mayExport: boolean;
    mayArchive: boolean;
    mayDelete: boolean;
    mayChangeArchive: boolean;
  };
  locked?: boolean;
  compact?: boolean;
  hideHeading?: boolean;
  registerTrigger: (id: string, element: HTMLElement | null) => void;
}) {
  const t = useTranslations();
  const resetAction = gates.editable &&
    group.reset?.onReset &&
    !group.rows.every(atDefault) && (
      <Reset
        {...group.reset}
        disabled={locked || group.rows.some(({ id }) => id === edit)}
      />
    );
  const showHeader =
    !hideHeading && (Boolean(group.title) || Boolean(resetAction));
  return (
    <section className={css.group}>
      {showHeader ? (
        <div className={css.groupHeader}>
          {group.title && <h2 className={css.groupHeading}>{group.title}</h2>}
          {resetAction}
        </div>
      ) : (
        resetAction && <div className={css.sectionAction}>{resetAction}</div>
      )}
      <Card size="tight" className={css.rows}>
        <SettingsRows>
          {group.rows.map((row) => {
            const allowed = rowEditable(row.id, gates);
            if (row.id === "export") {
              return (
                <ExportRowFrame
                  key={row.id}
                  row={{
                    id: "export",
                    label: typeof row.label === "string" ? row.label : "",
                    value: row.value,
                    hint: row.hint,
                    action: row.action,
                  }}
                  compact={compact}
                  showAction={allowed}
                />
              );
            }
            const activate =
              compact && canActivateOnPhone(row, allowed)
                ? () => {
                    if (!locked) onEdit(row.id);
                  }
                : undefined;
            return (
              <SettingsRow
                key={row.id}
                ref={(element) => {
                  if (activate) {
                    registerTrigger(
                      row.id,
                      element?.querySelector<HTMLElement>(
                        '[data-slot="settings-row-content"]',
                      ) ?? null,
                    );
                  } else if (!row.edit && row.id === "visibility") {
                    registerTrigger(row.id, element);
                  }
                }}
                tabIndex={row.id === "visibility" ? -1 : undefined}
                variant="profile"
                stackValue={compact}
                label={row.label}
                value={row.value}
                hint={row.hint}
                saveState={row.saved ? "saved" : undefined}
                onActivate={activate}
                activateDisabled={activate ? locked : undefined}
                action={
                  !activate &&
                  allowed &&
                  (row.action || row.edit || (row.reset && !atDefault(row))) ? (
                    <div className={css.rowActions}>
                      {row.action}
                      {!row.action && row.edit && (
                        <Button
                          ref={(element) => {
                            registerTrigger(row.id, element);
                          }}
                          variant="ghost"
                          size={compact ? "touch" : "page-action"}
                          aria-label={row.edit.label}
                          disabled={locked}
                          onClick={() => {
                            if (!locked) onEdit(row.id);
                          }}
                        >
                          {t("web.spaceManage.spaceSettings.edit")}
                        </Button>
                      )}
                      {!atDefault(row) && (
                        <Reset
                          onReset={row.reset}
                          disabled={locked || edit === row.id}
                          label={t("web.spaceManage.spaceSettings.resetLabel", {
                            label:
                              typeof row.label === "string"
                                ? row.label
                                : row.id,
                          })}
                        />
                      )}
                    </div>
                  ) : undefined
                }
              />
            );
          })}
        </SettingsRows>
      </Card>
    </section>
  );
}

export function SpaceSettingsView(props: SpaceSettingsViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const [subview, setSubview] = useState<SpaceSettingsSectionId | undefined>(
    props.initialPhoneSection,
  );
  const indexRef = useRef<HTMLDivElement>(null);
  const returnSubviewRef = useRef<SpaceSettingsSectionId | undefined>(
    undefined,
  );
  const editTriggersRef = useRef(new Map<string, HTMLElement>());
  const registerTrigger = (id: string, element: HTMLElement | null) => {
    if (element) editTriggersRef.current.set(id, element);
    else editTriggersRef.current.delete(id);
  };
  useLayoutEffect(() => {
    if (subview !== undefined || !returnSubviewRef.current) return;
    const section = returnSubviewRef.current;
    returnSubviewRef.current = undefined;
    const container = props.phone ? indexRef.current : document;
    const selector = props.phone
      ? `[data-phone-section="${section}"]`
      : `[data-open-section="${section}"]`;
    container
      ?.querySelector<HTMLElement>(selector)
      ?.focus({ preventScroll: true });
  }, [subview, props.phone]);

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
        backLabel={t("web.spaceManage.spaceSettings.backToSpaces")}
        backHref={directoryHref}
        onNavigate={navigation.onNavigate}
      />
    );
  }
  if (props.state === "loading") {
    return <SpaceSettingsLoading phone={props.phone} />;
  }

  const ready = !props.notice;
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
  const gates = {
    editable,
    mayOpenHeld,
    mayExport,
    mayArchive,
    mayDelete,
    mayChangeArchive,
  };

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

  const looksReleased = isReleased("space_looks", navigation.released);
  const identityRows: SpaceSetting[] = [];
  const addressRows: SpaceSetting[] = [];
  for (const row of props.general) {
    if (row.id === "slug") {
      addressRows.push(editable ? row : withoutEdits(row));
    } else if (lookIds.has(row.id)) {
      if (looksReleased) identityRows.push(editable ? row : withoutEdits(row));
    } else {
      identityRows.push(editable ? row : withoutEdits(row));
    }
  }
  const hasLookRow = identityRows.some(({ id }) => lookIds.has(id));

  const rawAccessRows = props.access?.rows ?? [];
  const accessRowsList: SpaceSetting[] = [
    ...(!props.personal && props.access
      ? [
          visibilityRow(
            t,
            props.organization,
            props.access,
            props.limitLineEnd,
            mayOpenHeld,
            editable || mayOpenHeld,
          ),
        ]
      : []),
    ...rawAccessRows.map((row) => (editable ? row : withoutEdits(row))),
    ...(props.advanced
      ? [buildAgentRoleRow(t, props.advanced.agentRole, editable)]
      : []),
    ...(!props.personal && props.advanced?.agentApproval
      ? [buildAgentApprovalRow(t, props.advanced.agentApproval, editable)]
      : []),
  ];

  const joinRow = props.agents.find(({ id }) => id === "join");
  const extraAgentRows = props.agents
    .filter(({ id }) => id !== "join")
    .map((row) => (editable ? row : withoutEdits(row)));

  const exportRows = props.danger
    .filter(({ id }) => id === "export")
    .map((row) => (mayExport ? row : withoutEdits(row)));
  const endRows = props.danger
    .filter(({ id }) => id !== "export")
    .map((row) =>
      row.id === "delete"
        ? mayDelete
          ? row
          : withoutEdits(row)
        : row.id === "archive"
          ? mayArchive
            ? row
            : withoutEdits(row)
          : mayChangeArchive
            ? row
            : withoutEdits(row),
    );

  const thresholdRows =
    !props.personal && props.advanced?.healthThresholds?.rows.length
      ? goalLimitRows(t, props.advanced.healthThresholds, editable)
      : [];

  const allEditableRows = [
    ...identityRows,
    ...addressRows,
    ...accessRowsList,
    ...(joinRow ? [joinRow] : []),
    ...extraAgentRows,
    ...thresholdRows,
    ...exportRows,
    ...endRows,
  ];
  const editPending = allEditableRows.some(
    (row) => row.id === props.edit && row.edit?.pending,
  );
  const confirmationPresentation = (dialog: ConfirmDialogProps) =>
    props.phone ? "full" : dialog.presentation;
  const actionConfirmation =
    confirmation?.kind === "danger" ? undefined : confirmation;
  const visibilityConfirmation =
    actionConfirmation?.kind === "visibility" ? actionConfirmation : undefined;
  const dialogActionConfirmation =
    actionConfirmation?.kind === "visibility" ? undefined : actionConfirmation;
  const confirmationPending =
    confirmation?.kind === "danger"
      ? Boolean(confirmation.dialog.confirmLoading)
      : Boolean(actionConfirmation?.pending);
  const locked = Boolean(props.pending) || editPending || confirmationPending;

  const advancedRowsList: SpaceSetting[] = [
    ...addressRows,
    ...(props.advanced?.joinCode
      ? [buildJoinCodeRow(t, props.advanced.joinCode, editable, locked)]
      : []),
    ...(joinRow ? [joinRow] : []),
    ...extraAgentRows,
    ...exportRows,
  ];

  const hasGoalLimits = thresholdRows.length > 0;
  const hasAdvanced =
    advancedRowsList.length > 0 || filled(props.spaceAdvancedSettings);
  const hasEndSpace = endRows.length > 0;
  const hasJoinPrompt = Boolean(joinRow);

  const quietRow = thresholdRows.find((row) => row.id === "silence");
  const summaryRow = quietRow ?? thresholdRows[0];
  const goalSummary =
    summaryRow &&
    typeof summaryRow.label === "string" &&
    typeof summaryRow.value === "string"
      ? t("web.spaceManage.spaceSettings.goalLimitsSummary", {
          label: summaryRow.label,
          value: summaryRow.value,
        })
      : t("web.spaceManage.spaceSettings.goalLimitsCount", {
          count: thresholdRows.length,
        });

  function openSubview(id: SpaceSettingsSectionId) {
    props.onEdit();
    setSubview(id);
    if (id === "advanced" || id === "goal-limits") props.onAdvanced(true);
  }

  const openButton = (id: SpaceSettingsSectionId, sectionTitle: string) => (
    <Button
      variant="ghost"
      size="page-action"
      data-open-section={id}
      aria-label={t("web.spaceManage.spaceSettings.openSection", {
        section: sectionTitle,
      })}
      onClick={() => {
        openSubview(id);
      }}
    >
      {t("web.spaceManage.spaceSettings.open")}
    </Button>
  );

  const moreRows: SpaceSetting[] = [
    ...(joinRow && editable && joinRow.action
      ? [
          {
            id: "join",
            label: joinRow.label,
            value: "",
            action: joinRow.action,
          },
        ]
      : []),
    ...(hasGoalLimits
      ? [
          {
            id: "goal-limits",
            label: t("web.spaceManage.spaceSettings.goalLimits"),
            value: goalSummary,
            action: openButton(
              "goal-limits",
              t("web.spaceManage.spaceSettings.goalLimits"),
            ),
          },
        ]
      : []),
    ...(hasAdvanced
      ? [
          {
            id: "advanced",
            label: t("web.spaceManage.spaceSettings.advanced"),
            value: t("web.spaceManage.spaceSettings.advancedSummary"),
            action: openButton(
              "advanced",
              t("web.spaceManage.spaceSettings.advanced"),
            ),
          },
        ]
      : []),
    ...(hasEndSpace
      ? [
          {
            id: "end-space",
            label: t("web.spaceManage.spaceSettings.endThisSpace"),
            value: t("web.spaceManage.spaceSettings.endThisSpaceSummary"),
            action: openButton(
              "end-space",
              t("web.spaceManage.spaceSettings.endThisSpace"),
            ),
          },
        ]
      : []),
  ];

  const desktopCards: CardGroup[] = [
    ...(identityRows.length > 0
      ? [{ id: "identity", rows: identityRows }]
      : []),
    ...(accessRowsList.length > 0
      ? [
          {
            id: "access",
            title: t("web.spaceManage.spaceSettings.whoGetsIn"),
            rows: accessRowsList,
          },
        ]
      : []),
    ...(moreRows.length > 0
      ? [
          {
            id: "more",
            title: t("web.spaceManage.spaceSettings.more"),
            rows: moreRows,
          },
        ]
      : []),
  ];

  const phoneItems: {
    id: SpaceSettingsSectionId;
    title: string;
    icon: LucideIcon;
  }[] = [
    ...(identityRows.length > 0
      ? [
          {
            id: "identity" as const,
            title: hasLookRow
              ? t("web.spaceManage.spaceSettings.nameAndLook")
              : t("web.spaceManage.spaceSettings.nameAndAbout"),
            icon: Settings2,
          },
        ]
      : []),
    ...(accessRowsList.length > 0
      ? [
          {
            id: "access" as const,
            title: t("web.spaceManage.spaceSettings.whoGetsIn"),
            icon: Shield,
          },
        ]
      : []),
    ...(hasJoinPrompt
      ? [
          {
            id: "join-prompt" as const,
            title: t("web.spaceManage.spaceSettings.joinPrompt"),
            icon: MessageSquareText,
          },
        ]
      : []),
    ...(hasGoalLimits
      ? [
          {
            id: "goal-limits" as const,
            title: t("web.spaceManage.spaceSettings.goalLimits"),
            icon: Target,
          },
        ]
      : []),
    ...(hasAdvanced
      ? [
          {
            id: "advanced" as const,
            title: t("web.spaceManage.spaceSettings.advanced"),
            icon: SlidersHorizontal,
          },
        ]
      : []),
    ...(hasEndSpace
      ? [
          {
            id: "end-space" as const,
            title: t("web.spaceManage.spaceSettings.endThisSpace"),
            icon: Archive,
          },
        ]
      : []),
  ];

  const availableSubviewIds = new Set(phoneItems.map(({ id }) => id));
  const activeSubview =
    subview &&
    availableSubviewIds.has(subview) &&
    (props.phone ||
      subview === "goal-limits" ||
      subview === "advanced" ||
      subview === "end-space")
      ? subview
      : undefined;

  const subviewTitle = (id: SpaceSettingsSectionId) =>
    phoneItems.find((item) => item.id === id)?.title ??
    t("web.spaceManage.spaceSettings.title");

  const pageTitle = activeSubview
    ? subviewTitle(activeSubview)
    : t("web.spaceManage.spaceSettings.title");

  const backControl = activeSubview ? (
    props.phone ? (
      <IconButton
        label={t("web.spaceManage.spaceSettings.back")}
        icon={ArrowLeft}
        onClick={() => {
          returnSubviewRef.current = activeSubview;
          setSubview(undefined);
        }}
      />
    ) : (
      <Button
        variant="ghost"
        size="sm"
        leadingIcon={ChevronLeft}
        className={css.subviewBack}
        onClick={() => {
          returnSubviewRef.current = activeSubview;
          setSubview(undefined);
        }}
      >
        {t("web.spaceManage.spaceSettings.backToSettings")}
      </Button>
    )
  ) : undefined;

  const editingRow =
    props.edit && !visibilityConfirmation
      ? allEditableRows.find(
          (row) =>
            row.id === props.edit && row.edit && rowEditable(row.id, gates),
        )
      : undefined;

  function renderSubview(id: SpaceSettingsSectionId) {
    if (id === "identity") {
      return (
        <SettingsCard
          group={{ id: "identity", rows: identityRows }}
          edit={props.edit}
          onEdit={props.onEdit}
          gates={gates}
          locked={locked}
          compact={props.phone}
          hideHeading
          registerTrigger={registerTrigger}
        />
      );
    }
    if (id === "access") {
      return (
        <SettingsCard
          group={{ id: "access", rows: accessRowsList }}
          edit={props.edit}
          onEdit={props.onEdit}
          gates={gates}
          locked={locked}
          compact={props.phone}
          hideHeading
          registerTrigger={registerTrigger}
        />
      );
    }
    if (id === "join-prompt" && joinRow) {
      return (
        <SettingsCard
          group={{ id: "join-prompt", rows: [joinRow] }}
          edit={props.edit}
          onEdit={props.onEdit}
          gates={gates}
          locked={locked}
          compact={props.phone}
          hideHeading
          registerTrigger={registerTrigger}
        />
      );
    }
    if (id === "goal-limits") {
      return (
        <SettingsCard
          group={{
            id: "goal-limits",
            rows: thresholdRows,
            reset: props.advanced?.healthThresholds?.onReset
              ? {
                  label: t("web.spaceManage.spaceSettings.resetGoalHealth"),
                  onReset: props.advanced.healthThresholds.onReset,
                }
              : undefined,
          }}
          edit={props.edit}
          onEdit={props.onEdit}
          gates={gates}
          locked={locked}
          compact={props.phone}
          hideHeading
          registerTrigger={registerTrigger}
        />
      );
    }
    if (id === "advanced") {
      return (
        <div className={css.subview}>
          {advancedRowsList.length > 0 && (
            <SettingsCard
              group={{ id: "advanced", rows: advancedRowsList }}
              edit={props.edit}
              onEdit={props.onEdit}
              gates={gates}
              locked={locked}
              compact={props.phone}
              hideHeading
              registerTrigger={registerTrigger}
            />
          )}
          {props.spaceAdvancedSettings}
        </div>
      );
    }
    return (
      <SettingsCard
        group={{ id: "end-space", rows: endRows }}
        edit={props.edit}
        onEdit={props.onEdit}
        gates={gates}
        locked={locked}
        compact={props.phone}
        hideHeading
        registerTrigger={registerTrigger}
      />
    );
  }

  return (
    <SettingsLayout
      key={viewStateKey(namespace, spaceId)}
      composition="shell"
      title={pageTitle}
      compact={props.phone}
      hideHeading={props.phone && !activeSubview}
      back={backControl}
      className={css.page}
    >
      <>
        {props.spaceBanner}
        {!props.notice && <FrameOfflineNotice />}
        <SpaceNotice notice={props.notice} />
        {props.archive?.byline && (
          <Banner
            tone="neutral"
            title={props.archive.byline}
            titleElement="span"
            layout="stacked"
            detail={props.archive.detail ?? archiveEffect(t)}
            actions={
              mayChangeArchive &&
              props.archive.restore && (
                <Button
                  variant="ghost"
                  size="page-action"
                  onClick={props.archive.restore}
                >
                  {t("web.spaceManage.spaceSettings.restore")}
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
        {activeSubview ? (
          <div className={props.phone ? css.phoneSection : css.subview}>
            {renderSubview(activeSubview)}
          </div>
        ) : props.phone ? (
          <div ref={indexRef}>
            <Card size="tight" className={css.phoneIndex}>
              {phoneItems.map(({ id, title, icon }) => (
                <SettingsPhoneRow
                  key={id}
                  data-phone-section={id}
                  label={title}
                  leading={<Icon icon={icon} />}
                  onClick={() => {
                    openSubview(id);
                  }}
                />
              ))}
            </Card>
          </div>
        ) : (
          desktopCards.map((group) => (
            <SettingsCard
              key={group.id}
              group={group}
              edit={props.edit}
              onEdit={props.onEdit}
              gates={gates}
              locked={locked}
              registerTrigger={registerTrigger}
            />
          ))
        )}
        {editingRow?.edit && (
          <EditorDialog
            key={editorKey(editingRow.id, editingRow.edit)}
            row={editingRow}
            edit={editingRow.edit}
            phone={props.phone}
            onClose={() => {
              props.onEdit();
            }}
            confirmNotice={
              editingRow.id === "visibility"
                ? props.visibilityConfirmNotice
                : undefined
            }
            locked={locked}
            readOnly={!rowEditable(editingRow.id, gates)}
            finalFocus={() =>
              editTriggersRef.current.get(editingRow.id) ?? null
            }
          />
        )}
        {visibilityConfirmation && (
          <ConfirmDialog
            open
            role="dialog"
            width="question"
            presentation={props.phone ? "sheet" : "dialog"}
            title={visibilityConfirmation.title}
            description={visibilityConfirmation.description}
            cancelLabel={
              visibilityConfirmation.cancelLabel ??
              t("web.spaceManage.spaceSettings.cancel")
            }
            confirmLabel={
              visibilityConfirmation.label ??
              t("web.spaceManage.spaceSettings.save")
            }
            confirmLoading={visibilityConfirmation.pending}
            confirmLoadingLabel={visibilityConfirmation.label}
            dismissible={!visibilityConfirmation.pending}
            notice={
              visibilityConfirmation.error ? (
                <Notice tone="danger" role="alert">
                  {visibilityConfirmation.error}
                </Notice>
              ) : visibilityConfirmation.value === "Private" ? (
                props.visibilityConfirmNotice
              ) : undefined
            }
            finalFocus={() => editTriggersRef.current.get("visibility") ?? null}
            onOpenChange={(open, details) => {
              if (open || visibilityConfirmation.pending) return;
              if (details.returnValue !== "confirm") {
                props.onCloseConfirmation();
                return;
              }
              details.cancel();
              visibilityConfirmation.onConfirm?.();
            }}
          >
            {visibilityConfirmation.children}
          </ConfirmDialog>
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
        {dialogActionConfirmation && (
          <ActionDialog
            title={dialogActionConfirmation.title}
            backLabel={t("web.spaceManage.spaceSettings.backToSpaceSettings")}
            description={dialogActionConfirmation.description}
            phone={props.phone}
            full
            onClose={() => {
              if (!dialogActionConfirmation.pending)
                props.onCloseConfirmation();
            }}
            actions={
              (dialogActionConfirmation.cancelLabel !== null ||
                dialogActionConfirmation.label !== undefined) && (
                <>
                  {dialogActionConfirmation.cancelLabel !== null && (
                    <Button
                      size="page-action"
                      disabled={dialogActionConfirmation.pending}
                      onClick={props.onCloseConfirmation}
                    >
                      {dialogActionConfirmation.cancelLabel ??
                        t("web.spaceManage.spaceSettings.cancel")}
                    </Button>
                  )}
                  {dialogActionConfirmation.label !== undefined && (
                    <Button
                      variant={
                        dialogActionConfirmation.quiet ? "secondary" : "primary"
                      }
                      size="page-action"
                      loading={dialogActionConfirmation.pending}
                      loadingLabel={dialogActionConfirmation.label}
                      onClick={() => {
                        if (!dialogActionConfirmation.pending)
                          dialogActionConfirmation.onConfirm?.();
                      }}
                    >
                      {dialogActionConfirmation.label}
                    </Button>
                  )}
                </>
              )
            }
          >
            {(dialogActionConfirmation.error ||
              dialogActionConfirmation.children) && (
              <div
                className={css.confirmationBody}
                data-follows={
                  dialogActionConfirmation.description ? "" : undefined
                }
              >
                {dialogActionConfirmation.error && (
                  <Notice tone="danger" role="alert">
                    {dialogActionConfirmation.error}
                  </Notice>
                )}
                {dialogActionConfirmation.children}
              </div>
            )}
          </ActionDialog>
        )}
      </>
    </SettingsLayout>
  );
}

"use client";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import {
  connectionMissing,
  connectionMissingKey,
  refusalText,
} from "../../../../shell/action-result";
import { routePath } from "../../../../routes";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { ProfileRowAction } from "../../profile-row-action";
import { Notice } from "@lorebay/ui/notice";
import { usePhonePreference } from "@lorebay/ui/popover";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SettingsTray } from "@lorebay/ui/tray";
import { MoreHorizontal } from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { useAccountDestination } from "../account-page";
import { DeletedAccountView } from "../sign-in/deleted-account-view";
import { FreshSignInView } from "../sign-in/fresh-sign-in-view";
import { usernameWebBase } from "../sign-in/username-view";
import {
  profileInitial,
  type DeleteAccount,
  type DownloadRefusal,
  type EmailChange,
  type ProfileAccount,
  type ProfileField,
  type ProfilePanel,
  type ProfileViewProps,
} from "./model";
import { ProfileDeleteDialog } from "./profile-delete-dialog";
import { ProfileEditor } from "./profile-editor";
import { ProfilePhotoEditor } from "./profile-photo-editor";
import { sameTimeZone, timeZoneLabel } from "./time-zones";
import styles from "./profile-view.module.css";

export type { ProfileViewProps } from "./model";

const detailFields = ["username", "email", "zone"] as const;

type PhotoLayout = { compact: boolean; container: HTMLElement };

function matchesDeletion(
  account: ProfileAccount,
  deletion: Pick<DeleteAccount, "accountId" | "confirmation" | "by">,
) {
  if (deletion.accountId !== account.id) return false;
  return deletion.by === "email"
    ? Boolean(account.email) && deletion.confirmation === account.email
    : Boolean(account.username) && deletion.confirmation === account.username;
}

function Address({ value }: { value: string }) {
  return (
    <bdi>
      {value.split(/(?<=[@.\-])/u).map((part, index) => (
        <Fragment key={index}>
          {index > 0 && <wbr />}
          {part}
        </Fragment>
      ))}
    </bdi>
  );
}

function PendingEmail({
  change,
  currentAddress,
  confirmBoth,
}: {
  change: EmailChange;
  currentAddress: string;
  confirmBoth?: boolean;
}) {
  const t = useTranslations();
  const sent = change.linksSent ?? [];
  const both = sent.length >= 2 || (sent.length === 0 && confirmBoth === true);
  const one = sent.length === 1 || (sent.length === 0 && confirmBoth === false);
  const confirmedKnown =
    change.currentConfirmed === true || change.newConfirmed === true;
  const firstAddress =
    sent.length >= 2 ? (sent[0] ?? currentAddress) : currentAddress;
  const nextAddress =
    sent.length === 1
      ? (sent[0] ?? change.address)
      : sent.length >= 2
        ? (sent[1] ?? change.address)
        : change.address;
  if (
    change.state === "pending" &&
    change.newConfirmed &&
    (!both || change.currentConfirmed)
  )
    return null;
  let message: ReactNode;
  if (change.state === "expired") {
    const bothOpen = both && !change.currentConfirmed && !change.newConfirmed;
    message = bothOpen
      ? t.rich("web.account.profile.pendingEmail.expiredBoth", {
          current: () => <Address value={firstAddress} />,
          next: () => <Address value={nextAddress} />,
        })
      : t.rich("web.account.profile.pendingEmail.expiredOne", {
          address: () => (
            <Address
              value={both && change.newConfirmed ? firstAddress : nextAddress}
            />
          ),
        });
  } else if (both && (sent.length >= 2 || confirmedKnown)) {
    message = t.rich(
      change.currentConfirmed
        ? "web.account.profile.pendingEmail.pendingBothCurrent"
        : change.newConfirmed
          ? "web.account.profile.pendingEmail.pendingBothNew"
          : "web.account.profile.pendingEmail.pendingBoth",
      {
        current: () => <Address value={firstAddress} />,
        next: () => <Address value={nextAddress} />,
      },
    );
  } else if (one) {
    message = t.rich("web.account.profile.pendingEmail.pendingOne", {
      next: () => <Address value={nextAddress} />,
    });
  } else {
    message = t.rich("web.account.profile.pendingEmail.pendingUnknown", {
      next: () => <Address value={change.address} />,
    });
  }

  return (
    <div className={styles.pending}>
      <span
        className={styles.pendingStatus}
        data-expired={change.state === "expired" || undefined}
      >
        <span>{message}</span>
      </span>
    </div>
  );
}

export function ProfileLoading({ rows }: { rows: number }) {
  const t = useTranslations();
  return (
    <SettingsTray>
      <div
        role="status"
        aria-label={t("web.account.profile.loading")}
        aria-busy="true"
      >
        <div className={styles.loadingIdentity} aria-hidden="true">
          <Skeleton shape="circle" className={styles.loadingAvatar} />
          <div className={styles.loadingName}>
            <Skeleton />
            <Skeleton />
          </div>
        </div>
        {Array.from({ length: rows }, (_, row) => (
          <div key={row} className={styles.loadingRow} aria-hidden="true">
            <Skeleton />
            <Skeleton />
            <Skeleton />
          </div>
        ))}
      </div>
    </SettingsTray>
  );
}

function ProfileContent({
  props,
  compact,
  profile,
  onPhotoLayout,
}: {
  props: Extract<ProfileViewProps, { state: "ready" | "offline-cached" }>;
  compact: boolean;
  profile: RefObject<HTMLDivElement | null>;
  onPhotoLayout: (layout: PhotoLayout) => void;
}) {
  const t = useTranslations();
  const questionPhone = usePhonePreference() === true;
  const {
    account,
    emailChange,
    frame,
    exportHref: suppliedExportHref,
    deletionRefusal,
    deletionRefusalOrgs,
    deletion,
    save,
    deleting,
  } = props;
  const offlineMessage =
    refusalText(t, {
      messageKey: connectionMissingKey,
      detail: connectionMissing,
    }) ?? connectionMissing;
  const downloadRefusals: Record<
    DownloadRefusal,
    { title: string; detail: string }
  > = {
    expired: {
      title: t("web.account.profile.downloadRefusals.expiredTitle"),
      detail: t("web.account.profile.downloadRefusals.expiredDetail"),
    },
    refused: {
      title: t("web.account.profile.downloadRefusals.refusedTitle"),
      detail: t("web.account.profile.downloadRefusals.refusedDetail"),
    },
    voided: {
      title: t("web.account.profile.downloadRefusals.voidedTitle"),
      detail: t("web.account.profile.downloadRefusals.voidedDetail"),
    },
    voided_space_deleted: {
      title: t("web.account.profile.downloadRefusals.voidedTitle"),
      detail: t(
        "web.account.profile.downloadRefusals.voidedSpaceDeletedDetail",
      ),
    },
  };
  const fieldLabels: Record<ProfileField, string> = {
    name: t("web.account.profile.fields.name"),
    username: t("web.account.profile.fields.username"),
    email: t("web.account.profile.fields.email"),
    zone: t("web.account.profile.fields.zone"),
  };
  const editFieldLabels: Record<ProfileField, string> = {
    name: t("web.account.profile.editField.name"),
    username: t("web.account.profile.editField.username"),
    email: t("web.account.profile.editField.email"),
    zone: t("web.account.profile.editField.zone"),
  };
  const exportDestination = useAccountDestination(
    frame,
    "settings_export",
    suppliedExportHref,
  );
  const exportHref = suppliedExportHref && exportDestination;
  const email =
    props.confirmBoth &&
    emailChange?.state === "pending" &&
    emailChange.newConfirmed &&
    !emailChange.currentConfirmed
      ? emailChange.address
      : account.email;
  const canShowDeletion = isReleased("account_deletion", frame.released);
  const hasTokens = isReleased("tokens", frame.released);
  const hasWebhooks = isReleased("webhooks", frame.released);
  const offline = props.state === "offline-cached";
  const editable = props.editableFields
    ? new Set<ProfileField | "photo">(props.editableFields)
    : null;
  const visibleFields = detailFields.filter(
    (field) => field !== "email" || Boolean(email),
  );
  const canOpenDeletion = Boolean(
    canShowDeletion &&
    deletion &&
    (props.onDelete || deletionRefusal) &&
    matchesDeletion(account, deletion),
  );
  // An open edit stays through a drop, so what is typed or chosen isn't lost.
  const active =
    (props.panel === "photo" && !props.onSavePhoto) ||
    (props.panel === "delete" && !canOpenDeletion) ||
    (props.panel !== null &&
      props.panel !== "photo" &&
      props.panel !== "delete" &&
      editable &&
      !editable.has(props.panel))
      ? null
      : props.panel;
  const previousPanel = useRef<ProfilePanel | null>(null);
  const busy = save?.state === "saving" || deleting;
  const blocked = offline || busy;

  useLayoutEffect(() => {
    // The main landmark survives account and availability changes within Profile.
    const container = profile.current?.closest("main");
    if (container) onPhotoLayout({ compact, container });
  }, [compact, onPhotoLayout, profile]);

  useLayoutEffect(() => {
    const previous = previousPanel.current;
    if (previous && !active) {
      const target =
        profile.current?.querySelector<HTMLElement>(
          `[data-profile-edit="${previous}"]`,
        ) ?? profile.current?.querySelector<HTMLElement>("[data-profile-menu]");
      target?.focus({ preventScroll: true });
    }
    previousPanel.current = active;
  }, [active, profile]);

  const close = () => {
    if (!busy) props.onPanelChange(null);
  };

  function follow(event: MouseEvent<HTMLElement>, href: string) {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.altKey ||
      event.shiftKey
    )
      return;
    event.preventDefault();
    frame.onNavigate(href);
  }

  function action(
    name: ProfilePanel,
    label: string,
    display: string,
    className: string | undefined,
  ): ReactNode {
    if (
      offline ||
      (name === "photo" && !props.onSavePhoto) ||
      (name !== "photo" &&
        name !== "delete" &&
        editable &&
        !editable.has(name)) ||
      (active === "zone" && name === "zone")
    )
      return null;
    return compact ? (
      <Button
        data-profile-edit={name}
        size="touch"
        variant="ghost"
        className={className}
        aria-label={label === display ? undefined : label}
        aria-disabled={blocked || undefined}
        onClick={() => {
          props.onPanelChange(name);
        }}
      >
        {display}
      </Button>
    ) : (
      <ProfileRowAction
        data-profile-edit={name}
        className={className}
        aria-label={label === display ? undefined : label}
        aria-disabled={blocked || undefined}
        onClick={() => {
          props.onPanelChange(name);
        }}
      >
        {display}
      </ProfileRowAction>
    );
  }

  const sheetField =
    active === "name" || active === "username" || active === "email"
      ? active
      : undefined;

  const offer =
    !offline &&
    active !== "zone" &&
    props.deviceZoneOffer &&
    !sameTimeZone(props.deviceZoneOffer, account.zone)
      ? props.deviceZoneOffer
      : undefined;
  const zoneActions = offer ? (
    <div className={styles.actions}>
      <Button
        size="lg"
        variant={compact && !active ? "primary" : "secondary"}
        disabled={blocked || active !== null}
        onClick={() => {
          props.onSaveField("zone", offer);
        }}
      >
        {t("web.account.profile.zoneOffer.update")}
      </Button>
      <Button
        size="lg"
        variant={compact ? "secondary" : "ghost"}
        disabled={blocked}
        onClick={() => {
          props.onDismissZoneOffer(offer);
        }}
      >
        {t("web.account.profile.zoneOffer.dismiss")}
      </Button>
    </div>
  ) : null;

  const zoneEditable = !editable || editable.has("zone");
  const canMenuZone = compact && !offline && zoneEditable;
  const canMenuExport = compact && !offline && Boolean(exportHref);
  const canMenuDelete = compact && !offline && canOpenDeletion;
  const hasPhoneMenu = canMenuZone || canMenuExport || canMenuDelete;
  const showDesktopDeletionRow =
    !compact && canShowDeletion && (deletion || deletionRefusal);
  const showPhoneRefusalRow =
    compact && canShowDeletion && Boolean(deletionRefusal);
  const showSecondaryCard =
    (!compact && Boolean(exportHref)) ||
    Boolean(showDesktopDeletionRow) ||
    showPhoneRefusalRow;
  const zoneOfferBanner = offer && (
    <div className={styles.zoneOffer}>
      <Notice tone="info" title={t("web.account.profile.zoneOffer.title")}>
        <p>
          {t.rich("web.account.profile.zoneOffer.description", {
            zone: () => <bdi>{timeZoneLabel(offer)}</bdi>,
          })}
        </p>
        {!compact && zoneActions}
      </Notice>
      {compact && zoneActions}
      {save?.field === "zone" && save.state === "error" && (
        <Notice tone="danger" role="alert">
          {save.message}
        </Notice>
      )}
    </div>
  );
  const fieldValue = (field: ProfileField) =>
    field === "username" ? (
      <Address
        value={`${usernameWebBase(props.webBase)}${account.username ? routePath("namespace", { namespace: account.username }) : "/"}`}
      />
    ) : field === "email" ? (
      <Address value={email} />
    ) : (
      timeZoneLabel(account.zone)
    );
  const canEditField = (field: ProfileField) =>
    !offline && (!editable || editable.has(field));

  return (
    <>
      {offline ? (
        <OfflineNotice onRetry={props.onRetry} />
      ) : (
        <FrameOfflineNotice />
      )}
      <div
        ref={profile}
        className={styles.profile}
        data-compact={compact || undefined}
      >
        {props.downloadRefusal && (
          <Notice
            variant="tinted"
            tone="danger"
            title={downloadRefusals[props.downloadRefusal].title}
            role="alert"
            className={styles.refusedDownload}
          >
            {downloadRefusals[props.downloadRefusal].detail}
          </Notice>
        )}
        {props.deleteError && !canOpenDeletion && (
          <Notice
            variant="tinted"
            tone="danger"
            role="alert"
            className={styles.refusedDownload}
          >
            {props.deleteError}
          </Notice>
        )}
        <div className={styles.cards}>
          <SettingsTray>
            {compact ? (
              <div className={styles.phoneIdentity}>
                {hasPhoneMenu && (
                  <div className={styles.phoneMenuWrap}>
                    <Menu presentation="popover">
                      <MenuTrigger
                        render={
                          <IconButton
                            data-profile-menu=""
                            icon={MoreHorizontal}
                            label={t("web.account.profile.heading")}
                          />
                        }
                      />
                      <MenuContent align="end">
                        {canMenuZone && (
                          <MenuItem
                            value="zone"
                            disabled={blocked}
                            label={`${fieldLabels.zone}, ${timeZoneLabel(account.zone)}`}
                            onSelect={() => {
                              if (!blocked) props.onPanelChange("zone");
                            }}
                          >
                            <span className={styles.menuZoneItem}>
                              <span>{fieldLabels.zone}</span>
                              <span className={styles.menuZoneValue}>
                                {timeZoneLabel(account.zone)}
                              </span>
                            </span>
                          </MenuItem>
                        )}
                        {canMenuExport && exportHref && (
                          <MenuItem
                            value="export"
                            label={t("web.account.profile.export.action")}
                            render={<a href={exportHref} />}
                            onClick={(event) => {
                              follow(event, exportHref);
                            }}
                          >
                            {t("web.account.profile.export.action")}
                          </MenuItem>
                        )}
                        {canMenuDelete && (
                          <MenuItem
                            value="delete"
                            disabled={blocked}
                            label={t(
                              deletionRefusal
                                ? "web.account.profile.delete.inspectAction"
                                : "web.account.profile.deleteRow.action",
                            )}
                            onSelect={() => {
                              if (!blocked) props.onPanelChange("delete");
                            }}
                          >
                            {t(
                              deletionRefusal
                                ? "web.account.profile.delete.inspectAction"
                                : "web.account.profile.deleteRow.action",
                            )}
                          </MenuItem>
                        )}
                      </MenuContent>
                    </Menu>
                  </div>
                )}
                <Avatar
                  size="profile"
                  className={styles.avatar}
                  aria-hidden="true"
                >
                  {account.photo && <AvatarImage src={account.photo} alt="" />}
                  <AvatarFallback>
                    {profileInitial(account.name)}
                  </AvatarFallback>
                </Avatar>
                {action(
                  "photo",
                  t("web.account.profile.changePhoto"),
                  t("web.account.profile.changePhoto"),
                  styles.photoAction,
                )}
              </div>
            ) : (
              <div className={styles.identity}>
                <Avatar
                  size="profile"
                  className={styles.avatar}
                  aria-hidden="true"
                >
                  {account.photo && <AvatarImage src={account.photo} alt="" />}
                  <AvatarFallback>
                    {profileInitial(account.name)}
                  </AvatarFallback>
                </Avatar>
                <h3 dir="auto">{account.name}</h3>
                <div className={styles.identityActions}>
                  {action(
                    "photo",
                    t("web.account.profile.changePhoto"),
                    t("web.account.profile.changePhoto"),
                    styles.photoAction,
                  )}
                  {action(
                    "name",
                    editFieldLabels.name,
                    t("web.account.profile.editAction"),
                    styles.editName,
                  )}
                </div>
              </div>
            )}
            <SettingsRows
              className={styles.rows}
              render={
                <section aria-label={t("web.account.profile.detailsLabel")} />
              }
            >
              <div
                className={styles.record}
                data-slot="settings-row-group"
                data-hidden={!compact || undefined}
                key="name"
              >
                {compact ? (
                  <SettingsRow
                    variant="profile"
                    label={fieldLabels.name}
                    value={<bdi>{account.name}</bdi>}
                    onActivate={
                      canEditField("name")
                        ? () => {
                            props.onPanelChange("name");
                          }
                        : undefined
                    }
                    activateId="name"
                    activateLabel={editFieldLabels.name}
                    activateDisabled={blocked}
                  />
                ) : null}
              </div>
              {visibleFields.map((field) => {
                const showRow = !compact || offline || field !== "zone";
                const showSavedZone =
                  compact && field === "zone" && active === "zone";
                return (
                  <div
                    className={styles.record}
                    data-slot="settings-row-group"
                    data-hidden={
                      (!showRow && active !== field && !offer) || undefined
                    }
                    key={field}
                  >
                    {showRow ? (
                      <SettingsRow
                        variant="profile"
                        label={fieldLabels[field]}
                        value={fieldValue(field)}
                        hint={
                          field === "email" && emailChange ? (
                            <PendingEmail
                              change={emailChange}
                              currentAddress={account.email}
                              confirmBoth={props.confirmBoth}
                            />
                          ) : undefined
                        }
                        onActivate={
                          compact && canEditField(field)
                            ? () => {
                                props.onPanelChange(field);
                              }
                            : undefined
                        }
                        activateId={compact ? field : undefined}
                        activateLabel={
                          compact ? editFieldLabels[field] : undefined
                        }
                        activateDisabled={compact ? blocked : undefined}
                        action={
                          !compact
                            ? action(
                                field,
                                editFieldLabels[field],
                                t("web.account.profile.editAction"),
                                styles.rowAction,
                              )
                            : undefined
                        }
                      />
                    ) : showSavedZone ? (
                      <p className={styles.savedZone}>
                        {t("web.account.profile.savedZone", {
                          zone: timeZoneLabel(account.zone),
                        })}
                      </p>
                    ) : null}
                    {field === "zone" && active === "zone" && (
                      <ProfileEditor
                        key="zone"
                        field="zone"
                        value={account.zone}
                        initialValue={props.initialDraft}
                        timeZones={props.timeZones}
                        deviceZone={props.deviceZone}
                        compact={compact}
                        save={save?.field === "zone" ? save : undefined}
                        webBase={props.webBase}
                        hasTokens={hasTokens}
                        hasWebhooks={hasWebhooks}
                        confirmBoth={props.confirmBoth}
                        onSave={(value) => {
                          if (!busy) props.onSaveField("zone", value);
                        }}
                        onCancel={close}
                      />
                    )}
                    {field === "zone" && zoneOfferBanner}
                  </div>
                );
              })}
            </SettingsRows>
            {!offline && (
              <div role="status" className={styles.saveMessage}>
                {save?.state === "saved"
                  ? save.message
                  : save?.state === "saving" && active == null
                    ? t("web.account.profile.saving")
                    : null}
              </div>
            )}
          </SettingsTray>
          {showSecondaryCard && (
            <SettingsTray>
              <SettingsRows>
                {!compact && exportHref && (
                  <div className={styles.record} data-slot="settings-row-group">
                    <SettingsRow
                      variant="profile"
                      label={t("web.account.profile.export.label")}
                      value={t("web.account.profile.export.value")}
                      action={
                        !offline && (
                          <Link
                            className={styles.rowAction}
                            href={exportHref}
                            onClick={(event) => {
                              follow(event, exportHref);
                            }}
                          >
                            {t("web.account.profile.export.action")}
                          </Link>
                        )
                      }
                    />
                  </div>
                )}
                {(showDesktopDeletionRow || showPhoneRefusalRow) && (
                  <div className={styles.record} data-slot="settings-row-group">
                    <SettingsRow
                      variant="profile"
                      label={t("web.account.profile.deleteRow.label")}
                      value={deletionRefusal ?? null}
                      action={
                        !compact && canOpenDeletion
                          ? action(
                              "delete",
                              t(
                                deletionRefusal
                                  ? "web.account.profile.delete.inspectAction"
                                  : "web.account.profile.deleteRow.action",
                              ),
                              t(
                                deletionRefusal
                                  ? "web.account.profile.delete.inspectAction"
                                  : "web.account.profile.deleteRow.action",
                              ),
                              deletionRefusal
                                ? styles.rowAction
                                : styles.deleteAction,
                            )
                          : undefined
                      }
                    />
                  </div>
                )}
              </SettingsRows>
            </SettingsTray>
          )}
        </div>
      </div>
      <ConfirmDialogPresence
        selection={sheetField}
        presentation={questionPhone ? "sheet" : "dialog"}
      >
        {(field, presence) => (
          <ProfileEditor
            key={field}
            field={field}
            presence={presence}
            value={account[field]}
            initialValue={props.initialDraft}
            timeZones={props.timeZones}
            deviceZone={props.deviceZone}
            compact={questionPhone}
            save={save?.field === field ? save : undefined}
            webBase={props.webBase}
            hasTokens={hasTokens}
            hasWebhooks={hasWebhooks}
            confirmBoth={props.confirmBoth}
            finalFocus={() =>
              profile.current?.querySelector<HTMLElement>(
                `[data-profile-edit="${field}"]`,
              ) ?? null
            }
            onSave={(value) => {
              if (!busy) props.onSaveField(field, value);
            }}
            onCancel={close}
          />
        )}
      </ConfirmDialogPresence>
      <ConfirmDialogPresence
        selection={
          active === "delete" && canOpenDeletion ? deletion : undefined
        }
        presentation={compact ? "full" : "dialog"}
      >
        {(selectedDeletion, presence) => (
          <ProfileDeleteDialog
            key={compact ? "full" : "dialog"}
            deletion={selectedDeletion}
            presence={presence}
            includeWebhooks={hasWebhooks}
            exportHref={exportHref}
            onFollow={follow}
            webBase={props.webBase}
            compact={compact}
            refusal={deletionRefusal}
            refusalOrgs={deletionRefusalOrgs}
            error={offline ? offlineMessage : props.deleteError}
            deleting={deleting}
            onClose={close}
            onDelete={(action, typed) => {
              if (!offline) props.onDelete?.(action, typed);
            }}
            finalFocus={() =>
              profile.current?.querySelector("[data-profile-edit=delete]") ??
              null
            }
          />
        )}
      </ConfirmDialogPresence>
    </>
  );
}

function ProfileDeleteSignIn(
  props: Extract<ProfileViewProps, { state: "fresh-sign-in" }>,
) {
  const t = useTranslations();
  const screen = useRef<HTMLDivElement>(null);

  const eligible =
    isReleased("account_deletion", props.frame.released) &&
    !props.deletionRefusal &&
    props.deletion.freshSignInRequired &&
    matchesDeletion(props.account, props.deletion);
  const available = eligible;
  const previouslyAvailable = useRef(false);

  useLayoutEffect(() => {
    if (!available && previouslyAvailable.current)
      screen.current?.querySelector("button")?.focus();
    previouslyAvailable.current = available;
  }, [available]);

  function canContinue() {
    return available && !props.offline && !props.busy;
  }

  return (
    <div ref={screen}>
      {available ? (
        <FreshSignInView
          key={`${encodeURIComponent(props.account.id)}:${encodeURIComponent(props.account.email)}`}
          title={t("web.account.profile.freshSignIn.title")}
          confirmation={{
            label: t("web.account.profile.freshSignIn.submit"),
            codeRequired: props.codeRequired,
            codeError: props.codeError,
            codeRule: props.codeRule,
          }}
          person={{
            ...props.account,
            initial: profileInitial(props.account.name),
            avatarUrl: props.account.photo,
          }}
          providers={props.providers}
          error={props.error}
          notice={props.notice}
          busy={props.busy}
          offline={props.offline}
          onCancel={props.onCancel}
          onSubmit={(password, code) => {
            if (canContinue()) props.onSubmit(password, code);
          }}
          onProvider={(provider) => {
            if (canContinue()) props.onProvider(provider);
          }}
        />
      ) : (
        <AddressStateView
          state="no-access"
          outside
          backLabel={t("web.account.profile.freshSignIn.backLabel")}
          onBack={props.onCancel}
        />
      )}
    </div>
  );
}

export function ProfileView(props: ProfileViewProps) {
  const t = useTranslations();
  const { frame, state, compact } = props;
  const profile = useRef<HTMLDivElement>(null);
  const [photoLayout, setPhotoLayout] = useState<PhotoLayout>();
  const offlinePhotoSave = {
    field: "photo",
    state: "error",
    message:
      refusalText(t, {
        messageKey: connectionMissingKey,
        detail: connectionMissing,
      }) ?? connectionMissing,
  } as const;
  if (state === "deleted")
    return (
      <DeletedAccountView
        state="deleted"
        organizations={props.organizations}
        signUpHref={props.signUpHref}
        onSignUp={props.onSignUp}
      />
    );
  if (state === "fresh-sign-in") return <ProfileDeleteSignIn {...props} />;

  const ready = "account" in props;
  const photo =
    (state === "ready" || state === "offline-cached") &&
    props.onSavePhoto &&
    props.panel === "photo"
      ? props
      : undefined;
  const settings = (() => {
    if (ready)
      return (
        <ProfileContent
          key={props.account.id}
          props={props}
          compact={compact}
          profile={profile}
          onPhotoLayout={setPhotoLayout}
        />
      );
    if (state === "loading")
      return (
        <ProfileLoading
          rows={
            compact ? 3 : isReleased("account_deletion", frame.released) ? 5 : 4
          }
        />
      );
    if ("onBack" in props)
      return (
        <AddressStateView
          state={props.state}
          phone={compact}
          onBack={props.onBack}
        />
      );
    return (
      <AddressStateView
        state="offline"
        phone={compact}
        onRetry={props.onRetry}
        detail={t("web.account.profile.offlineDetail")}
      />
    );
  })();
  return (
    <>
      {settings}
      <OverlayPresence
        selection={
          photo
            ? {
                accountId: photo.account.id,
                name: photo.account.name,
                photo: photo.account.photo,
                compact: photoLayout?.compact ?? false,
                save:
                  photo.state === "offline-cached"
                    ? offlinePhotoSave
                    : photo.save?.field === "photo"
                      ? photo.save
                      : undefined,
              }
            : undefined
        }
        selectionKey={photo?.account.id}
      >
        {({ accountId, ...editor }, lifecycle) =>
          photoLayout && (
            <ProfilePhotoEditor
              key={accountId}
              {...editor}
              container={photoLayout.container}
              lifecycle={lifecycle}
              onSave={(file) => {
                if (lifecycle.open && photo?.state === "ready")
                  photo.onSavePhoto?.(file);
              }}
              onClose={() => {
                if (
                  lifecycle.open &&
                  photo &&
                  photo.save?.state !== "saving" &&
                  !photo.deleting
                ) {
                  photo.onPanelChange(null);
                }
              }}
              finalFocus={() =>
                ready && props.account.id === accountId
                  ? (profile.current?.querySelector(
                      "[data-profile-edit=photo]",
                    ) ?? null)
                  : null
              }
            />
          )
        }
      </OverlayPresence>
    </>
  );
}

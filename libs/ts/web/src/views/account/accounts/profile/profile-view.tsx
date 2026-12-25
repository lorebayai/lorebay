"use client";

import { isReleased } from "../../../../capabilities";
import { connectionMissing } from "../../../../shell/action-result";
import { routePath } from "../../../../routes";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import { ConfirmDialogPresence } from "../../../../shell/confirm-dialog-presence";

import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../../shell/state-view";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import { Avatar, AvatarFallback, AvatarImage } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import { Link } from "@lorebay/ui/link";
import { ProfileRowAction } from "../../profile-row-action";
import { Notice } from "@lorebay/ui/notice";
import { SettingsRow } from "@lorebay/ui/settings-row";
import { Skeleton } from "@lorebay/ui/skeleton";
import { SettingsTray } from "@lorebay/ui/tray";
import { UserRound } from "lucide-react";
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
  profileFields,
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

const downloadRefusals: Record<
  DownloadRefusal,
  { title: string; detail: string }
> = {
  expired: {
    title: "That export has expired",
    detail:
      "Start a new one in the settings of the organization or space it was for.",
  },
  refused: {
    title: "That download was refused",
    detail: "The export doesn’t exist, or it isn’t yours.",
  },
  voided: {
    title: "That export can no longer be downloaded",
    detail:
      "Content was removed since it was made. Start a new one in the settings of the organization or space it was for.",
  },
};

const detailFields = ["username", "email", "zone"] as const;
const offlinePhotoSave = {
  field: "photo",
  state: "error",
  message: connectionMissing,
} as const;

type PhotoLayout = { compact: boolean; container: HTMLElement };

function matchesDeletion(
  account: ProfileAccount,
  deletion: Pick<DeleteAccount, "accountId" | "email">,
) {
  return (
    Boolean(account.email) &&
    deletion.accountId === account.id &&
    deletion.email === account.email
  );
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
  if (
    change.state === "pending" &&
    change.newConfirmed &&
    (!confirmBoth || change.currentConfirmed)
  )
    return null;
  let message: ReactNode;
  if (change.state === "expired") {
    const bothOpen =
      confirmBoth && !change.currentConfirmed && !change.newConfirmed;
    message = bothOpen ? (
      <>
        The links to <Address value={currentAddress} /> and{" "}
        <Address value={change.address} /> expired. Edit your email to send new
        ones.
      </>
    ) : (
      <>
        The link to{" "}
        <Address
          value={
            confirmBoth && change.newConfirmed ? currentAddress : change.address
          }
        />{" "}
        expired. Edit your email to send a new one.
      </>
    );
  } else if (confirmBoth) {
    const status = change.currentConfirmed
      ? "Waiting for the new address."
      : change.newConfirmed
        ? "Waiting for the current address."
        : "Waiting for both links.";
    message = (
      <>
        We sent links to <Address value={currentAddress} /> and{" "}
        <Address value={change.address} />. {status}
      </>
    );
  } else {
    message = (
      <>
        We sent a link to <Address value={change.address} />. Your email changes
        once you confirm it.
      </>
    );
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
  return (
    <SettingsTray heading="Your profile" icon={UserRound}>
      <div role="status" aria-label="Loading profile" aria-busy="true">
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
  const {
    account,
    emailChange,
    frame,
    exportHref: suppliedExportHref,
    deletionRefusal,
    deletion,
    save,
    deleting,
  } = props;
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
  const canDelete = Boolean(
    canShowDeletion &&
    !deletionRefusal &&
    deletion &&
    props.onDelete &&
    matchesDeletion(account, deletion),
  );
  // An open edit stays through a drop, so what is typed or chosen isn't lost.
  const active =
    (props.panel === "photo" && !props.onSavePhoto) ||
    (props.panel === "delete" && !canDelete) ||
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
    if (previous && !active)
      profile.current
        ?.querySelector<HTMLElement>(`[data-profile-edit="${previous}"]`)
        ?.focus({ preventScroll: true });
    previousPanel.current = active;
  }, [active, profile]);

  const close = () => {
    if (!busy) props.onPanelChange(null);
  };

  function follow(event: MouseEvent<HTMLAnchorElement>, href: string) {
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
      (active === name && name !== "photo" && name !== "delete")
    )
      return null;
    return compact ? (
      <Button
        data-profile-edit={name}
        size="touch"
        variant="secondary"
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

  function editor(field: ProfileField) {
    if (field !== active) return null;
    return (
      <ProfileEditor
        key={field}
        field={field}
        value={account[field]}
        initialValue={props.initialDraft}
        timeZones={props.timeZones}
        deviceZone={props.deviceZone}
        compact={compact}
        save={save?.field === field ? save : undefined}
        webBase={props.webBase}
        hasTokens={hasTokens}
        hasWebhooks={hasWebhooks}
        confirmBoth={props.confirmBoth}
        onSave={(value) => {
          if (!busy) props.onSaveField(field, value);
        }}
        onCancel={close}
      />
    );
  }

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
        disabled={blocked}
        onClick={() => {
          props.onSaveField("zone", offer);
        }}
      >
        Update time zone
      </Button>
      <Button
        size="lg"
        variant={compact ? "secondary" : "ghost"}
        disabled={blocked}
        onClick={() => {
          props.onDismissZoneOffer(offer);
        }}
      >
        Dismiss
      </Button>
    </div>
  ) : null;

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
        <SettingsTray
          heading="Your profile"
          icon={UserRound}
          trayClassName={compact ? styles.flatTray : undefined}
        >
          <div>
            <div className={styles.identity}>
              <Avatar
                size="profile"
                className={styles.avatar}
                aria-hidden="true"
              >
                {account.photo && <AvatarImage src={account.photo} alt="" />}
                <AvatarFallback>{profileInitial(account.name)}</AvatarFallback>
              </Avatar>
              <h3 dir="auto">{account.name}</h3>
              <div className={styles.identityActions}>
                {action(
                  "photo",
                  "Change photo",
                  "Change photo",
                  styles.photoAction,
                )}
                {action("name", "Edit name", "Edit", styles.editName)}
              </div>
            </div>
            {editor("name")}
          </div>
          <section aria-label="Profile details" className={styles.rows}>
            {visibleFields.map((field) => (
              <div className={styles.record} key={field}>
                <SettingsRow
                  variant="profile"
                  label={profileFields[field]}
                  value={
                    field === "username" ? (
                      <Address
                        value={`${usernameWebBase(props.webBase)}${account.username ? routePath("namespace", { namespace: account.username }) : "/"}`}
                      />
                    ) : field === "email" ? (
                      <Address value={email} />
                    ) : (
                      timeZoneLabel(account.zone)
                    )
                  }
                  hint={
                    field === "email" && emailChange ? (
                      <PendingEmail
                        change={emailChange}
                        currentAddress={account.email}
                        confirmBoth={props.confirmBoth}
                      />
                    ) : undefined
                  }
                  action={action(
                    field,
                    `Edit ${profileFields[field].toLowerCase()}`,
                    "Edit",
                    styles.rowAction,
                  )}
                />
                {editor(field)}
                {field === "zone" && offer && (
                  <div className={styles.zoneOffer}>
                    <Notice tone="info" title="Update your time zone?">
                      <p>Your device uses {timeZoneLabel(offer)}.</p>
                      {!compact && zoneActions}
                    </Notice>
                    {compact && zoneActions}
                    {save?.field === "zone" && save.state === "error" && (
                      <Notice tone="danger" role="alert">
                        {save.message}
                      </Notice>
                    )}
                  </div>
                )}
              </div>
            ))}
            {exportHref && (
              <div className={styles.record}>
                <SettingsRow
                  variant="profile"
                  label="Export"
                  value="Your personal spaces"
                  action={
                    !offline && (
                      <Link
                        className={styles.rowAction}
                        href={exportHref}
                        onClick={(event) => {
                          follow(event, exportHref);
                        }}
                      >
                        Export my spaces
                      </Link>
                    )
                  }
                />
              </div>
            )}
            {canShowDeletion && (deletion || deletionRefusal) && (
              <div className={styles.record}>
                <SettingsRow
                  variant="profile"
                  label="Delete account"
                  value={deletionRefusal ?? null}
                  action={
                    canDelete
                      ? action(
                          "delete",
                          "Delete my account…",
                          "Delete my account…",
                          styles.rowAction,
                        )
                      : undefined
                  }
                />
              </div>
            )}
          </section>
          {!offline && (
            <div role="status" className={styles.saveMessage}>
              {save?.state === "saved"
                ? save.message
                : save?.state === "saving" && active == null
                  ? "Saving…"
                  : null}
            </div>
          )}
        </SettingsTray>
      </div>
      <ConfirmDialogPresence
        selection={active === "delete" && canDelete ? deletion : undefined}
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
            compact={compact}
            error={offline ? connectionMissing : props.deleteError}
            deleting={deleting}
            onClose={close}
            onDelete={(action) => {
              if (!offline) props.onDelete?.(action);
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
          title="Confirm it’s you"
          confirmation={{
            label: "Sign in and delete",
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
          backLabel="Back to Profile"
          onBack={props.onCancel}
        />
      )}
    </div>
  );
}

export function ProfileView(props: ProfileViewProps) {
  const { frame, state, compact } = props;
  const profile = useRef<HTMLDivElement>(null);
  const [photoLayout, setPhotoLayout] = useState<PhotoLayout>();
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
        detail="Reconnect to load this page."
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

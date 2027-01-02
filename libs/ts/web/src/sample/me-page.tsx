import { useLocale } from "#translator";
import { useMedia } from "@lorebay/ui/goal-live-road";
import { routePath } from "../routes";
import { settingsCompactViewport } from "../shell/settings-frame";
import { profileInitial } from "../views/account/accounts/profile/model";
import { digestTime } from "../views/catch-up/notifications/notification-settings/model";
import { SettingsStorySection } from "./settings";
import { world } from "@lorebay/ui/story-data";
import { requestAddress } from "@lorebay/ui/widget-content";
import type { NavEntry } from "../slots";
import { ProfileView } from "../views/account/accounts/profile/profile-view";
import type {
  DeleteAccount,
  DownloadRefusal,
  EmailChange,
  ProfileField,
  ProfilePanel,
  ProfileSave,
} from "../views/account/accounts/profile/model";
import {
  ConfirmEmailLinkView,
  EmailChangeConfirmedView,
} from "../views/account/accounts/sign-up/email-link-view";
import type { NotificationPreview } from "../views/catch-up/notifications/notification-settings/model";
import { NotificationSettingsView } from "../views/catch-up/notifications/notification-settings/notification-settings-view";
import {
  accountLinks,
  accountProviders,
  authenticatorCodeRule,
} from "./account";
import { activeWork } from "./people";
import { sampleBases } from "./ways-in";
import {
  changedEmail,
  deletionRefusalSample,
  deletionSample,
  offeredZone,
  onlyOwnerOf,
  pendingEmail,
  profileAccount,
  profileExportHref,
  profileZones,
  sampleUsernameError,
  worstProfile,
} from "./profile";
import {
  SettingsStoryDestination,
  useMountedSettingsStoryFrame,
  useSettingsStoryNavigation,
} from "./settings";
import {
  notificationExample,
  notificationMutes,
  notificationPreferences,
  worstCaseNotificationMutes,
} from "./notification-settings";
import {
  personalRequestQueue,
  useSignedInOwnAgents,
} from "./space-story-route";
import { storyCredentials, storyOrganizations } from "./story-account";
import { Activity, useEffect, useRef, useState, type ReactNode } from "react";
import type { StorySession } from "./space-story-route";
import {
  SettingsAddressVisit,
  type SettingsFrameData,
} from "../shell/settings-frame";
import { AppearanceStory, SecurityStory, TokensStory } from "./account-story";
import { currentStoryReader } from "./story-account";
import { storyFrameScope } from "./story-frame";
import { type DestinationOrigin } from "./sample-destination";
import type { MeFrame, MeScreen } from "./me-navigation";
import { RoutedSettingsStory } from "./settings";
import { signedInSearchGroups } from "./space-story-route";

export default function MePage({
  frame,
  personalLinks,
  screen,
  origin,
  onNavigate,
  openRecord,
  recordActive,
  record,
}: {
  frame: MeFrame;
  personalLinks: SettingsFrameData["personalLinks"];
  screen: MeScreen;
  onNavigate: (href: string) => void;
  openRecord: (href: string) => void;
  origin: DestinationOrigin & { session: StorySession };
  recordActive: boolean;
  record: ReactNode;
}) {
  const { session } = origin;
  const reader = origin.signedIn;
  const signedIn = reader && currentStoryReader(session, reader);
  const scope = signedIn?.fixture
    ? storyFrameScope(frame, session, signedIn)
    : frame;
  const pages = {
    settings: (
      <ProfileStory key="me" released={frame.released} initial="me-index" />
    ),
    profile: (
      <ProfileStory key="profile" released={frame.released} initial="default" />
    ),
    notifications: (
      <NotificationSettingsStory released={frame.released} scenario="default" />
    ),
    appearance: <AppearanceStory state="default" />,
    security: <SecurityStory key="security" state="default" />,
    sessions: <SecurityStory key="sessions" state="sessions" />,
    tokens: <TokensStory state="default" />,
  };
  return (
    <RoutedSettingsStory.Provider
      value={{
        readerId: signedIn?.access.id ?? "",
        session,
        openRecord,
        signedIn,
        frame: {
          released: frame.released,
          restrictedTo: frame.restrictedTo,
          viewer: scope.viewer,
          namespace: scope.namespace,
          spaces: scope.spaces,
          spaceId: scope.spaceId,
          section: scope.section,
          counts: scope.counts,
          settingsNamespace: scope.settingsNamespace,
          searchGroups:
            signedIn?.fixture && frame.searchGroups?.length
              ? signedInSearchGroups(session, scope.spaces, signedIn)
              : frame.searchGroups,
          personalLinks,
          appearance: frame.appearance,
          phoneNotificationsSummary: frame.phoneNotificationsSummary,
        },
        follow: (next) => {
          onNavigate(next);
          return true;
        },
      }}
    >
      <Activity mode={recordActive ? "hidden" : "visible"}>
        <SettingsAddressVisit.Provider key={signedIn?.access.id} value={false}>
          {pages[screen]}
        </SettingsAddressVisit.Provider>
      </Activity>
      {record}
    </RoutedSettingsStory.Provider>
  );
}

type ProfileScenario =
  | "default"
  | "editing"
  | "photo"
  | "username-taken"
  | "email-pending"
  | "email-links-sent"
  | "one-link"
  | "time-zone"
  | "time-zone-offer"
  | "me-index"
  | "delete"
  | "delete-small"
  | "delete-large"
  | "delete-recent-large"
  | "only-owner"
  | "worst-case"
  | "loading"
  | "unknown"
  | "no-access"
  | "offline"
  | "offline-cached"
  | "edit-email"
  | "email-expired"
  | "email-confirmed"
  | "email-link"
  | "email-other-link"
  | "name-saving"
  | "name-error"
  | "zone-updated"
  | "photo-sending"
  | "photo-network"
  | "photo-too-big"
  | "photo-error"
  | "delete-recent"
  | "delete-failed"
  | "fresh-sign-in"
  | "fresh-sign-in-two-step"
  | "deleted";

const firstPanel: Partial<Record<ProfileScenario, ProfilePanel>> = {
  editing: "name",
  "name-saving": "name",
  "name-error": "name",
  photo: "photo",
  "photo-sending": "photo",
  "photo-network": "photo",
  "photo-too-big": "photo",
  "photo-error": "photo",
  "username-taken": "username",
  "edit-email": "email",
  "time-zone": "zone",
  delete: "delete",
  "delete-small": "delete",
  "delete-large": "delete",
  "delete-recent-large": "delete",
  "only-owner": "delete",
  "delete-recent": "delete",
  "delete-failed": "delete",
};

const sampleSave: Partial<Record<ProfileScenario, ProfileSave>> = {
  "username-taken": {
    field: "username",
    state: "error",
    message: "This address is taken. Try elena-ortiz-2.",
  },
  "name-saving": { field: "name", state: "saving" },
  "name-error": {
    field: "name",
    state: "error",
    message: "Couldn’t save your name. Try again.",
  },
  "photo-sending": {
    field: "photo",
    state: "saving",
    progress: 0.62,
  },
  "photo-network": {
    field: "photo",
    state: "error",
    code: "network",
    retryable: true,
    message: "No connection",
  },
  "photo-too-big": {
    field: "photo",
    state: "error",
    code: "too_large",
    message: "Too big",
  },
  "photo-error": {
    field: "photo",
    state: "error",
    code: "send_failed",
    retryable: true,
    message: "Couldn’t be sent",
  },
  "zone-updated": {
    field: "zone",
    state: "saved",
    message: "Time zone saved.",
  },
  "email-confirmed": {
    field: "email",
    state: "saved",
    message: "Email changed.",
  },
  "email-links-sent": {
    field: "email",
    state: "saved",
    message: "Confirmation links sent.",
  },
};

const emailStates: Partial<Record<ProfileScenario, EmailChange>> = {
  "email-pending": pendingEmail,
  "email-links-sent": {
    ...pendingEmail,
    linksSent: [profileAccount.email, changedEmail],
  },
  "one-link": { ...pendingEmail, currentConfirmed: true },
  "email-expired": { ...pendingEmail, state: "expired" },
  "email-link": pendingEmail,
  "email-other-link": { ...pendingEmail, currentConfirmed: true },
};

export function ProfileStory({
  initial,
  released,
  settingsNavItems,
  pluginCommandsHref,
  downloadRefusal,
  confirmBoth,
  deletionSize,
  keepDeleting,
}: {
  initial: ProfileScenario;
  released?: ReadonlySet<string>;
  settingsNavItems?: readonly NavEntry[];
  pluginCommandsHref?: string;
  downloadRefusal?: DownloadRefusal;
  confirmBoth?: boolean;
  deletionSize?: Parameters<typeof deletionSample>[2];
  keepDeleting?: boolean;
}) {
  const storyCompact = useMedia(settingsCompactViewport);

  const { navigate, destination, onBack, scope, openRecord, recordPage } =
    useSettingsStoryNavigation(released);
  const freshRequired =
    initial !== "delete-recent" &&
    initial !== "delete-recent-large" &&
    initial !== "delete-failed";
  const [scenario, setScenario] = useState(initial);
  const [account, setAccount] = useState(() => {
    if (initial === "worst-case" || deletionSize === "large-counts")
      return worstProfile;
    if (initial === "zone-updated")
      return { ...profileAccount, zone: offeredZone };
    if (initial === "email-confirmed")
      return { ...profileAccount, email: changedEmail };
    if (scope?.readerId)
      return {
        ...profileAccount,
        id: scope.readerId,
        username: scope.signedIn?.personal ?? scope.readerId,
        name: scope.frame.viewer.name,
        email: scope.frame.viewer.email,
      };
    return profileAccount;
  });
  const reader = scope?.signedIn;
  const session = scope?.session;
  const agents = useSignedInOwnAgents(reader);
  const memberships =
    reader && session ? storyOrganizations(session, reader) : undefined;
  const credentials =
    reader && session ? storyCredentials(session, reader) : [];
  const deletion =
    memberships && reader
      ? {
          accountId: account.id,
          confirmation: account.email || account.username,
          by: account.email ? ("email" as const) : ("username" as const),
          freshSignInRequired: freshRequired,
          personal: {
            spaces: 0,
            goals: 0,
            files: 0,
            agents: 0,
            tokens: credentials.filter(
              ({ record, namespaceId }) =>
                namespaceId === reader.personal && record.kind === "token",
            ).length,
          },
          organizations: memberships.map(({ id, name }) => ({
            id,
            name,
            signIns: credentials.filter(
              ({ namespaceId, record }) =>
                namespaceId === id && record.kind === "terminal",
            ).length,
            tokens: credentials.filter(
              ({ namespaceId, record }) =>
                namespaceId === id &&
                record.kind === "token" &&
                record.state !== "stopped",
            ).length,
            agents:
              id === world.org.slug
                ? agents.flatMap((agent) => {
                    if (!agent.harness || agent.disconnectedAt) return [];
                    const work = activeWork([agent]);
                    return [
                      {
                        id: agent.id,
                        name: agent.name,
                        harness: agent.harness,
                        tone: agent.tone,
                        tasksCanceled: work.working.length,
                        plannedTasksReturned: work.plannedRecords.length,
                        goalsReleased: work.goalRecords.length,
                        requests: work.requests,
                      },
                    ];
                  })
                : [],
          })),
        }
      : deletionSample(
          account,
          freshRequired,
          deletionSize ??
            (initial === "delete-small"
              ? "small"
              : initial === "delete-large" || initial === "delete-recent-large"
                ? "large"
                : undefined),
        );
  const [shortcuts, setShortcuts] = useState(true);
  const [panel, setPanel] = useState<ProfilePanel | null>(
    firstPanel[initial] ?? null,
  );
  const [initialDraft, setInitialDraft] = useState(
    initial === "username-taken" ? onlyOwnerOf[0]?.id : undefined,
  );
  const [save, setSave] = useState(sampleSave[initial]);
  const [emailChange, setEmailChange] = useState(emailStates[initial]);
  const [pendingAction, setPendingAction] = useState(() =>
    initial === "fresh-sign-in" || initial === "fresh-sign-in-two-step"
      ? deletionSample(account, true)
      : undefined,
  );
  const [deleteError, setDeleteError] = useState(
    initial === "delete-failed"
      ? "Couldn’t delete your account. Try again."
      : undefined,
  );
  const [deleting, setDeleting] = useState(false);
  const [retainedOrganizations, setRetainedOrganizations] = useState(() =>
    initial === "deleted"
      ? deletionSample(account, false).organizations.map(({ name }) => name)
      : [],
  );
  const [authError, setAuthError] = useState<string>();
  const [codeError, setCodeError] = useState<string>();
  const [offered, setOffered] = useState<ReadonlySet<string>>(() => new Set());
  const [firstEmailConfirmed, setFirstEmailConfirmed] = useState(false);
  const needsCode = initial !== "fresh-sign-in";
  const { frame, mountedFrame } = useMountedSettingsStoryFrame(
    released,
    {
      onNavigate: navigate,
      singleKeyShortcuts: shortcuts,
      onSingleKeyShortcutsChange: setShortcuts,
    },
    scope,
    openRecord,
  );

  useEffect(() => {
    if (account.photo?.startsWith("blob:")) {
      const url = account.photo;
      return () => {
        URL.revokeObjectURL(url);
      };
    }
  }, [account.photo]);

  function closeOrOpen(next: ProfilePanel | null) {
    setInitialDraft(undefined);
    setSave(undefined);
    setDeleteError(undefined);
    setPanel(next);
  }

  function dismissZone(zone: string) {
    setOffered((previous) => new Set([...previous, zone]));
  }

  function commitField(field: ProfileField, value: string) {
    const error =
      field === "username" && account.username !== value
        ? sampleUsernameError(value)
        : undefined;
    if (error) {
      setSave({ field, state: "error", message: error });
      return;
    }

    setSave({ field, state: "saving" });
    window.setTimeout(() => {
      if (field === "email") {
        setEmailChange({ ...pendingEmail, address: value });
      } else {
        setAccount((previous) => ({ ...previous, [field]: value }));
      }
      if (field === "zone") dismissZone(value);
      if (panel === field) {
        setInitialDraft(undefined);
        setPanel((current) => (current === field ? null : current));
      }
      setSave({
        field,
        state: "saved",
        message:
          field === "email"
            ? "Confirmation links sent."
            : field === "zone"
              ? "Time zone saved."
              : "Saved.",
      });
    }, 250);
  }

  function savePhoto(file: File | null) {
    setSave({ field: "photo", state: "saving" });
    window.setTimeout(() => {
      const photo = file ? URL.createObjectURL(file) : undefined;
      setAccount((previous) => ({
        ...previous,
        photo,
      }));
      setPanel(null);
      setSave({
        field: "photo",
        state: "saved",
        message: file ? "Photo saved." : "Photo removed.",
      });
    }, 250);
  }

  function finishDeletion(action: DeleteAccount) {
    setPanel(null);
    setPendingAction(undefined);
    if (
      action.accountId === account.id &&
      (action.by === "email"
        ? action.confirmation === account.email
        : action.confirmation === account.username)
    ) {
      setRetainedOrganizations(action.organizations.map(({ name }) => name));
      setScenario("deleted");
    }
  }

  function startDeletion(action: DeleteAccount) {
    if (action.freshSignInRequired) {
      setPendingAction(action);
      return;
    }
    setDeleteError(undefined);
    setDeleting(true);
    if (keepDeleting) return;
    window.setTimeout(() => {
      setDeleting(false);
      if (initial === "delete-failed")
        setDeleteError("Couldn’t delete your account. Try again.");
      else finishDeletion(action);
    }, 350);
  }

  const retry = () => {
    setScenario("default");
  };

  const record = recordPage(frame);
  if (record) return record;
  if (destination)
    return (
      <SettingsStoryDestination
        href={destination}
        onBack={onBack}
        title={
          destination.endsWith("/settings/export")
            ? "Export my spaces"
            : undefined
        }
      />
    );
  if (scenario === "deleted")
    return (
      <ProfileView
        compact={storyCompact}
        state="deleted"
        frame={mountedFrame}
        webBase={sampleBases.web}
        organizations={retainedOrganizations}
        signUpHref={accountLinks.signUp}
        onSignUp={() => {
          navigate(accountLinks.signUp);
        }}
      />
    );
  if (pendingAction)
    return (
      <ProfileView
        compact={storyCompact}
        state="fresh-sign-in"
        account={account}
        deletion={pendingAction}
        frame={mountedFrame}
        webBase={sampleBases.web}
        providers={Object.values(accountProviders)}
        codeRequired={needsCode}
        codeRule={authenticatorCodeRule}
        error={authError}
        codeError={codeError}
        onCancel={() => {
          setPendingAction(undefined);
          setAuthError(undefined);
          setCodeError(undefined);
          setPanel("delete");
        }}
        onSubmit={(password, code) => {
          if (password !== "lorebay-review") {
            setAuthError("That email and password don’t match.");
          } else if (needsCode && code !== "123456") {
            setAuthError(undefined);
            setCodeError("That code doesn’t match. Try again.");
          } else {
            finishDeletion(pendingAction);
          }
        }}
        onProvider={() => {}}
      />
    );
  if (scenario === "email-link" || scenario === "email-other-link") {
    if (firstEmailConfirmed)
      return (
        <EmailChangeConfirmedView
          confirmBoth
          continueHref={routePath("settings_profile")}
          signedIn
        />
      );
    return (
      <ConfirmEmailLinkView
        kind="email_change"
        onConfirm={() => {
          if (scenario === "email-link") {
            setFirstEmailConfirmed(true);
          } else {
            setAccount({ ...account, email: changedEmail });
            setEmailChange(undefined);
            setSave(sampleSave["email-confirmed"]);
            setScenario("email-confirmed");
          }
        }}
      />
    );
  }

  const profileState =
    scenario === "loading" ||
    scenario === "offline" ||
    scenario === "unknown" ||
    scenario === "no-access"
      ? scenario
      : scenario === "offline-cached"
        ? "offline-cached"
        : "ready";
  const ready = profileState === "ready" || profileState === "offline-cached";
  const sectionFrame = ready
    ? { ...mountedFrame, settingsNavItems }
    : mountedFrame;
  return (
    <SettingsStorySection
      {...sectionFrame}
      pluginCommandsHref={pluginCommandsHref}
      state={profileState}
      screen="profile"
      title="Profile"
      initialIndex={scenario === "me-index" ? "me" : undefined}
      hideHeading={!ready && profileState !== "loading"}
      viewer={
        ready
          ? {
              ...mountedFrame.viewer,
              name: account.name,
              email: account.email,
              initial: profileInitial(account.name),
            }
          : mountedFrame.viewer
      }
    >
      {(compact) => {
        const common = {
          compact,
          frame: sectionFrame,
          webBase: sampleBases.web,
        };
        if (profileState === "loading")
          return <ProfileView {...common} state="loading" />;
        if (profileState === "offline")
          return <ProfileView {...common} state="offline" onRetry={retry} />;
        if (profileState === "unknown" || profileState === "no-access")
          return (
            <ProfileView {...common} state={profileState} onBack={retry} />
          );
        return (
          <ProfileView
            {...common}
            state={profileState}

            account={account}
            emailChange={emailChange}
            confirmBoth={confirmBoth}
            panel={panel}
            initialDraft={initialDraft}
            save={save}
            timeZones={profileZones}
            deviceZoneOffer={
              scenario === "time-zone-offer" && !offered.has(offeredZone)
                ? offeredZone
                : undefined
            }
            onDismissZoneOffer={dismissZone}
            onPanelChange={closeOrOpen}
            onSaveField={commitField}
            onSavePhoto={savePhoto}
            onRetryPhoto={
              scenario === "photo-network" || scenario === "photo-error"
                ? () => {
                    setSave({
                      field: "photo",
                      state: "saving",
                      progress: 0.62,
                    });
                  }
                : undefined
            }
            exportHref={profileExportHref()}
            downloadRefusal={downloadRefusal}
            deletionRefusal={
              scenario === "only-owner"
                ? deletionRefusalSample.sentence
                : undefined
            }
            deletionRefusalOrgs={
              scenario === "only-owner" ? deletionRefusalSample.orgs : undefined
            }
            deletion={deletion}
            deleting={deleting}
            deleteError={deleteError}
            onDelete={startDeletion}
            onRetry={retry}
          />
        );
      }}
    </SettingsStorySection>
  );
}

type NotificationScenario =
  | "default"
  | "request-email"
  | "request-only"
  | "waiting-off"
  | "digest"
  | "digest-off"
  | "weekly"
  | "muted"
  | "always-sent"
  | "worst-case"
  | "loading"
  | "unknown"
  | "no-access"
  | "offline"
  | "offline-cached"
  | "read-only"
  | "me-index";

export function NotificationSettingsStory({
  released,
  scenario,
}: {
  released?: ReadonlySet<string>;
  scenario: NotificationScenario;
}) {
  const locale = useLocale();
  const [state, setState] = useState(scenario);
  const [shortcuts, setShortcuts] = useState(true);
  const [preferences, setPreferences] = useState(() => ({
    requestEmails: state !== "waiting-off",
    digest: {
      ...notificationPreferences.digest,
      enabled: state !== "digest-off" && state !== "request-only",
      frequency: state === "weekly" ? ("weekly" as const) : ("daily" as const),
      timeZone:
        state === "worst-case"
          ? "America/Argentina/ComodRivadavia"
          : notificationPreferences.digest.timeZone,
    },
  }));
  const [preview, setPreview] = useState<NotificationPreview>(
    state === "digest" || state === "digest-off" || state === "weekly"
      ? "digest"
      : "request",
  );
  const [previewOpen, setPreviewOpen] = useState(state === "request-email");
  const previewTriggerRef = useRef<HTMLButtonElement>(null);
  const [mutedItems, setMutedItems] = useState(
    state === "muted"
      ? notificationMutes
      : state === "worst-case"
        ? worstCaseNotificationMutes
        : [],
  );
  const { navigate, destination, onBack, scope, openRecord, recordPage } =
    useSettingsStoryNavigation(released);
  const { frame, mountedFrame } = useMountedSettingsStoryFrame(
    released,
    {
      onNavigate: navigate,
      singleKeyShortcuts: shortcuts,
      onSingleKeyShortcutsChange: setShortcuts,
    },
    scope,
    openRecord,
  );
  const retry = () => {
    setState("default");
  };

  const record = recordPage(frame);
  if (record) return record;
  if (destination)
    return (
      <SettingsStoryDestination
        href={destination}
        onBack={onBack}
        title={
          destination === notificationExample.digest.row.href
            ? notificationExample.digest.row.title
            : destination ===
                (notificationExample.request.target.href &&
                  requestAddress({
                    ...notificationExample.request,
                    target: {
                      ...notificationExample.request.target,
                      href: notificationExample.request.target.href,
                    },
                  }))
              ? notificationExample.request.target.title
              : undefined
        }
      />
    );

  const reader = scope?.signedIn;
  const assigned =
    reader && scope.session
      ? personalRequestQueue(scope.session, reader.viewer.name, reader).pending
      : [];
  const digestRequest = assigned.find(
    ({ target }) => target.spaceId === "ops" && target.objectKey === "T-41",
  );
  const request = assigned.find(
    ({ id }) => id === notificationExample.request.id,
  );
  const currentPreview = !reader
    ? notificationExample
    : (preview === "request" ? request : digestRequest)
      ? {
          ...notificationExample,
          recipient: reader.viewer.name,
          digest: digestRequest
            ? {
                ...notificationExample.digest,
                row: {
                  ...notificationExample.digest.row,
                  href: digestRequest.target.href
                    ? requestAddress({
                        ...digestRequest,
                        target: {
                          ...digestRequest.target,
                          href: digestRequest.target.href,
                        },
                      })
                    : notificationExample.digest.row.href,
                },
              }
            : notificationExample.digest,
        }
      : undefined;
  const sectionState =
    state === "loading" ||
    state === "offline" ||
    state === "unknown" ||
    state === "no-access"
      ? state
      : state === "offline-cached"
        ? "offline-cached"
        : "ready";
  const ready = sectionState === "ready" || sectionState === "offline-cached";
  return (
    <SettingsStorySection
      {...mountedFrame}
      state={sectionState}
      screen="notifications"
      title="Notifications"
      initialIndex={state === "me-index" ? "me" : undefined}
      hideHeading={!ready && sectionState !== "loading"}
      phoneNotificationsSummary={
        ready
          ? [
              preferences.requestEmails ? "Requests" : "Requests off",
              preferences.digest.enabled
                ? (preferences.digest.frequency === "weekly"
                    ? "Weekly "
                    : "Daily ") + digestTime(preferences.digest.time, locale)
                : "Summary email off",
            ].join(" · ")
          : undefined
      }
    >
      {(compact) => {
        const common = { compact, frame: mountedFrame };
        if (sectionState === "loading")
          return <NotificationSettingsView {...common} state="loading" />;
        if (sectionState === "offline")
          return (
            <NotificationSettingsView
              {...common}
              state="offline"
              onRetry={retry}
            />
          );
        if (sectionState === "unknown" || sectionState === "no-access")
          return (
            <NotificationSettingsView
              {...common}
              state={sectionState}
              onBack={retry}
            />
          );
        return (
          <NotificationSettingsView
            {...common}
            state={sectionState}
            accountId={scope?.readerId ?? world.me.person}
            capabilities={{ notifier_channels: ["email"] }}
            preferences={preferences}
            example={currentPreview}
            mutedItems={mutedItems}
            canEdit={state !== "read-only"}
            onPreferencesChange={(next, nextPreview) => {
              setPreferences(next);
              if (nextPreview) setPreview(nextPreview);
            }}
            onUnmute={(id) => {
              setMutedItems((muted) => muted.filter((item) => item.id !== id));
            }}
            onRetry={retry}
            preview={preview}
            previewOpen={previewOpen}
            onPreviewOpenChange={setPreviewOpen}
            previewTriggerRef={previewTriggerRef}
            initialDisclosure={
              state === "muted" || state === "always-sent" ? state : undefined
            }
          />
        );
      }}
    </SettingsStorySection>
  );
}

import { host } from "@host";
import { pageTitleMetadata } from "../page-metadata";
import { webMessages } from "../../../messages";

import {
  accountDeletionPreviewItem,
  deleteAccount,
  deletionRefusalOrg,
} from "../../api/accounts";
import { getLocale } from "next-intl/server";
import { isReleased } from "../../capabilities";
import { readAppearance } from "../../server/appearance";
import { routePath } from "../../routes";
import { requestAddress } from "../../server/address";
import { call, newIdempotencyKey, WebApiError } from "../../server/caller";
import { readDiscovery, readReleasedSurfaces } from "../../server/discovery";
import { readProfile } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { SettingsReadFailure } from "../../shell/settings-section";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  toEmailChange,
  type DeleteAccount,
  type DeletionRefusalOrg,
} from "../../views/account/accounts/profile/model";
import { SettingsProfileClient } from "./settings-profile-client";

type DeletionPreviewRead = {
  deletion?: DeleteAccount;
  deletionRefusal?: string;
  deletionRefusalOrgs?: readonly DeletionRefusalOrg[];
};

function parseRefusalOrgs(
  members: Record<string, unknown> | undefined,
): DeletionRefusalOrg[] {
  const rawOrgs = members?.orgs;
  if (!Array.isArray(rawOrgs)) return [];
  const orgs: DeletionRefusalOrg[] = [];
  for (const org of rawOrgs) {
    const parsed = deletionRefusalOrg.safeParse(org);
    if (parsed.success) orgs.push(parsed.data);
  }
  return orgs;
}

async function readDeletionPreview(profile: {
  id: string;
  username: string;
  email: string | null;
}): Promise<DeletionPreviewRead> {
  try {
    await call(deleteAccount, {}, { idempotencyKey: newIdempotencyKey() });
    return {};
  } catch (error) {
    if (!(error instanceof WebApiError)) return {};
    if (error.status === 422 && Array.isArray(error.preview)) {
      return parseDeletionPreview(profile, error.preview);
    }
    if (error.status === 402 || error.status === 403 || error.status === 409) {
      return { deletionRefusal: error.detail ?? error.code };
    }
    return {};
  }
}

function parseDeletionPreview(
  profile: { id: string; username: string; email: string | null },
  raw: unknown[],
): DeletionPreviewRead {
  let personal: DeleteAccount["personal"];
  const organizations: DeleteAccount["organizations"][number][] = [];
  const lines: string[] = [];
  let deletionRefusal: string | undefined;
  let deletionRefusalOrgs: DeletionRefusalOrg[] = [];
  for (const item of raw) {
    const parsed = accountDeletionPreviewItem.safeParse(item);
    if (!parsed.success) continue;
    const entry = parsed.data;
    if (entry.kind === "namespace") {
      personal = {
        spaces: entry.spaces,
        goals: entry.goals,
        files: entry.files,
        agents: entry.agents,
        tokens: entry.tokens,
      };
    } else if (entry.kind === "org") {
      organizations.push({
        id: entry.namespace_id,
        name: entry.name,
        signIns: entry.sign_ins,
        cliSignIns: entry.cli_sign_ins,
        tokens: entry.tokens,
        staysAsFormerMember: entry.stays_as_former_member,
        passingRequests: entry.passing_requests?.map((group) => ({
          spaceId: group.space_id,
          spaceName: group.space_name,
          count: group.count,
          recipient: group.recipient,
        })),
        withdrawnRequests: entry.withdrawn_requests?.map((group) => ({
          spaceId: group.space_id,
          spaceName: group.space_name,
          count: group.count,
        })),
        agents: entry.agents.map((agent) => ({
          id: agent.id,
          name: agent.name,
          harness: agent.harness,
          tasksCanceled: agent.tasks_canceled,
          plannedTasksReturned: agent.planned_tasks_returned,
          goalsReleased: agent.goals_released,
          requests: agent.requests,
        })),
        ...(entry.private_work
          ? {
              privateWork: {
                tasksCanceled: entry.private_work.tasks_canceled,
                plannedTasksReturned: entry.private_work.planned_tasks_returned,
                requestsWithdrawn: entry.private_work.requests_withdrawn,
                goalsReleased: entry.private_work.goals_released,
                spaces: entry.private_work.spaces,
              },
            }
          : {}),
      });
    } else if (entry.kind === "host_line") {
      lines.push(entry.line);
    } else {
      deletionRefusal = entry.sentence;
      deletionRefusalOrgs = parseRefusalOrgs(entry.members);
    }
  }
  const by = profile.email ? "email" : "username";
  const confirmation = profile.email ?? profile.username;
  return {
    deletion: {
      accountId: profile.id,
      confirmation,
      by,
      freshSignInRequired: false,
      personal,
      organizations,
      ...(lines.length > 0 ? { lines } : {}),
    },
    ...(deletionRefusal ? { deletionRefusal } : {}),
    ...(deletionRefusal && deletionRefusalOrgs.length > 0
      ? { deletionRefusalOrgs }
      : {}),
  };
}

export const generateMetadata = pageTitleMetadata("settings_profile");

export async function renderProfileSettingsPage(
  route: "settings" | "settings_profile",
) {
  const address = await requestAddress();
  const returnPath = routePath(route);
  const result = await guardedRead(address, async () => {
    const access = await gate(route);
    if (access.kind === "notice") return { kind: "notice" as const };
    const viewer = await requireViewer(address);
    const [profile, discovery, namespace, appearance, released] =
      await Promise.all([
        readProfile(),
        readDiscovery(),
        pageNamespace(),
        readAppearance().catch(() => null),
        readReleasedSurfaces(),
      ]);
    const deletionRead = isReleased("account_deletion", released)
      ? await readDeletionPreview(profile)
      : {};
    return {
      kind: "open" as const,
      viewerId: viewer.userId,
      namespaceId: namespace.id,
      profile,
      discovery,
      offeredZone: appearance?.time_zone_offered ?? null,
      deletion: deletionRead.deletion,
      deletionRefusal: deletionRead.deletionRefusal,
      deletionRefusalOrgs: deletionRead.deletionRefusalOrgs,
    };
  });

  const title = webMessages(await getLocale()).shell.pageNames.settings_profile;
  if (result.kind === "failed") {
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={new URL(address, host.bases.web).href}
        sectionTitle={title}
      />
    );
  }
  if (result.value.kind === "notice") {
    return <LinkNoticePage />;
  }

  const {
    viewerId,
    namespaceId,
    profile,
    discovery,
    offeredZone,
    deletion,
    deletionRefusal,
    deletionRefusalOrgs,
  } = result.value;
  const usernameChange =
    discovery.capabilities.account.includes("username_change");
  const emailChangeEnabled =
    discovery.capabilities.account.includes("email_change");
  const confirmBoth =
    discovery.capabilities.flow_modes.email_change === "run"
      ? false
      : undefined;
  const initialEmailChange = toEmailChange(profile.email_change, profile.email);

  return (
    <>
      <DrawnNamespace id={namespaceId} address={address} />
      <SettingsProfileClient
        viewerId={viewerId}
        title={title}
        returnPath={returnPath as "/settings" | "/settings/profile"}
        initialAccount={{
          id: profile.id,
          name: profile.name,
          username: profile.username,
          email: profile.email ?? "",
          zone: profile.time_zone,
          photo: undefined,
        }}
        initialEmailChange={initialEmailChange}
        usernameChange={usernameChange}
        emailChangeEnabled={emailChangeEnabled}
        confirmBoth={confirmBoth}
        initialOfferedZone={offeredZone}
        exportHref={routePath("settings_export")}
        initialDeletion={deletion}
        initialDeletionRefusal={deletionRefusal}
        initialDeletionRefusalOrgs={deletionRefusalOrgs}
      />
    </>
  );
}

function SettingsProfilePage() {
  return renderProfileSettingsPage("settings_profile");
}

export default withAreas(["account"], SettingsProfilePage);

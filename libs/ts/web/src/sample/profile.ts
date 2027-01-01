import { routePath } from "../routes";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
  EmailChange,
  ProfileAccount,
} from "../views/account/accounts/profile/model";
import { person, world } from "@lorebay/ui/story-data";
import { fullDeparture } from "./org-members-states";
import { activeWork, sampleRoster } from "./people";
export { profileExportHref } from "./personal-settings-links";

export const profileAccount: ProfileAccount = {
  id: "acct-demo-elena",
  name: world.me.name,
  photo: world.me.photo,
  username: world.me.personal,
  email: world.me.email,
  zone: "Europe/Berlin",
};

export const worstProfile: ProfileAccount = {
  ...profileAccount,
  id: "acct-demo-long",
  name: world.worstCase.longNonLatinName,
  photo: undefined,
  username: world.worstCase.long.personal,
  email: world.worstCase.long.email,
};

export const onlyOwnerOf = [
  {
    id: world.org.slug,
    name: world.org.name,
    membersHref: routePath("members", { namespace: world.org.slug }),
  },
];

export const deletionRefusalSample = {
  sentence: "The server’s rule holds back account deletion.",
  orgs: [
    {
      id: world.org.id,
      slug: world.org.slug,
      name: world.org.name,
      only_member: false,
    },
    {
      id: "org-demo-elena-studio",
      slug: "elena-studio",
      name: "Elena’s studio",
      only_member: true,
    },
  ] satisfies [DeletionRefusalOrg, DeletionRefusalOrg],
};

export const changedEmail = "elena.ortiz@rowanfield.example";

export const pendingEmail: EmailChange = {
  address: changedEmail,
  state: "pending",
  currentConfirmed: false,
  newConfirmed: false,
};

export const offeredZone = "America/New_York";
export const profileZones = [
  profileAccount.zone,
  offeredZone,
  "America/Los_Angeles",
  "Asia/Singapore",
  "Pacific/Auckland",
  "UTC",
  ...Intl.supportedValuesOf("timeZone"),
];

export function sampleUsernameError(username: string) {
  return username.length === 1 ||
    username.length === 2 ||
    username === world.org.slug ||
    (world.slugs.taken as readonly string[]).includes(username) ||
    (world.slugs.reserved as readonly string[]).includes(username)
    ? "This address is taken. Try elena-ortiz-2."
    : undefined;
}

export function deletionSample(
  account: ProfileAccount,
  freshSignInRequired: boolean,
  size?:
    | "small"
    | "large"
    | "empty"
    | "large-counts"
    | "overflow"
    | "private-withdrawals",
): DeleteAccount {
  if (size === "overflow" || size === "private-withdrawals") {
    return deletionConflictSample(
      deletionSample(account, freshSignInRequired, "large"),
      size,
    );
  }
  if (size === "empty" || size === "large-counts") {
    const sample = deletionSample(account, freshSignInRequired, "large");
    const empty = size === "empty";
    return {
      ...sample,
      personal:
        !empty && sample.personal
          ? { ...sample.personal, spaces: 1234 }
          : undefined,
      organizations: empty ? [] : sample.organizations,
    };
  }
  const privateSpace = world.spaces[0];
  if (!privateSpace)
    throw new Error("The Rowanfield fixture is missing spaces.");
  const owner = person("jordan");
  if (!owner) throw new Error("The Rowanfield fixture is missing Jordan.");
  return {
    accountId: account.id,
    username: account.username,
    confirmation: account.email || account.username,
    by: account.email ? "email" : "username",
    freshSignInRequired,
    personal: {
      spaces: size === "large" ? 2 : 0,
      spaceNames:
        size === "large"
          ? [
              { id: "personal-notes", slug: "notes", name: "Elena’s notes" },
              {
                id: "apartment-search",
                slug: "apartment-search",
                name: "Apartment search",
              },
            ]
          : [],
      goals: 0,
      files: 0,
      agents: 0,
      tokens: 0,
      webhooks: 0,
    },
    organizations: [
      {
        id: world.org.id,
        name: world.org.name,
        slug: world.org.slug,
        staysAsFormerMember: true,
        signIns: new Set(
          sampleRoster.flatMap(({ signsIn }) => signsIn.map(({ id }) => id)),
        ).size,
        tokens: 2,
        spaceOwners:
          size === "small"
            ? []
            : size === "large"
              ? fullDeparture.spaceOwners.map(
                  ({
                    id,
                    name,
                    owners,
                    private: hidden,
                    gainingOwnerIds,
                    spaceSlug,
                  }) => ({
                    spaceId: id,
                    spaceName: name,
                    spaceSlug,
                    owners: owners.map((recipient) =>
                      recipient.id === account.username
                        ? { id: owner.id, name: owner.name, username: owner.id }
                        : recipient,
                    ),
                    private: hidden ?? false,
                    gainingOwnerIds: (gainingOwnerIds ?? []).map((id) =>
                      id === account.username ? owner.id : id,
                    ),
                    gainsAccess: Boolean(gainingOwnerIds?.length),
                  }),
                )
              : [
                  {
                    spaceId: privateSpace.id,
                    spaceName: privateSpace.name,
                    private: true,
                    gainsAccess: true,
                    gainingOwnerIds: [owner.id],
                    owners: [
                      { id: owner.id, username: owner.id, name: owner.name },
                    ],
                  },
                ],
        passingGoals:
          size === "small"
            ? []
            : [
                {
                  spaceId: privateSpace.id,
                  spaceName: privateSpace.name,
                  goalId: "goal-launch-faq",
                  key: "G-1",
                  title: "Launch FAQ",
                  recipient: {
                    id: owner.id,
                    username: owner.id,
                    name: owner.name,
                  },
                },
              ],
        agents:
          size === "large"
            ? fullDeparture.agents.map(({ agent, tasks, canceledTasks }) => ({
                id: agent.id,
                name: agent.name,
                harness: agent.harness ?? "",
                tone: agent.tone,
                tasksCanceled: tasks,
                plannedTasksReturned: 0,
                goalsReleased: 0,
                requests: 0,
                canceledTasks,
              }))
            : sampleRoster
                .slice(0, size === "small" ? 1 : undefined)
                .map((record) => {
                  const { goalRecords, working, plannedRecords, requests } =
                    activeWork([record]);
                  return {
                    id: record.id,
                    name: record.name,
                    harness: record.harness,
                    tone: record.tone,
                    tasksCanceled: working.length,
                    plannedTasksReturned: plannedRecords.length,
                    goalsReleased: goalRecords.length,
                    requests,
                  };
                }),
      },
    ],
  };
}

function deletionConflictSample(
  sample: DeleteAccount,
  kind: "overflow" | "private-withdrawals",
): DeleteAccount {
  if (kind === "overflow") {
    return {
      ...sample,
      organizations: sample.organizations.map((org) => ({
        ...org,
        agents: org.agents.slice(0, 1).map((agent) => ({
          ...agent,
          tasksCanceled: 0,
          canceledTasks: [],
          plannedTasksReturned: 1,
          returnedTasks: agent.canceledTasks?.slice(0, 1),
          requests: 1,
        })),
      })),
    };
  }
  return {
    ...sample,
    personal: undefined,
    organizations: sample.organizations.map((org) => ({
      ...org,
      agents: [],
      spaceOwners: undefined,
      passingGoals: undefined,
      privateWork: {
        tasksCanceled: 1,
        requestsWithdrawn: 5,
        plannedTasksReturned: 0,
        goalsReleased: 0,
        spaces: 1,
      },
    })),
  };
}

export const deletionStepUpSample = {
  mismatch: `Type ${profileAccount.email || profileAccount.username} to delete your account.`,
  terminalName: "work-laptop",
  longTerminalName:
    "work-laptop-for-invoice-reconciliation-and-quarterly-research",
};

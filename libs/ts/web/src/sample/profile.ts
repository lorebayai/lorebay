import { routePath } from "../routes";
import type {
  DeleteAccount,
  DeletionRefusalOrg,
  EmailChange,
  ProfileAccount,
} from "../views/account/accounts/profile/model";
import { person, world } from "@lorebay/ui/story-data";
import { activeWork, sampleRoster } from "./people";
export { profileExportHref } from "./personal-settings-links";

export const profileAccount: ProfileAccount = {
  id: "acct-demo-elena",
  name: world.me.name,
  username: world.me.personal,
  email: world.me.email,
  zone: "Europe/Berlin",
};

const jordan = person("jordan");
if (!jordan) throw new Error("The Rowanfield fixture is missing Jordan.");

export const ownerProfile: ProfileAccount = {
  ...profileAccount,
  id: "acct-demo-jordan",
  name: jordan.name,
  username: jordan.id,
  email: jordan.email,
};

export const worstProfile: ProfileAccount = {
  ...profileAccount,
  id: "acct-demo-long",
  name: world.worstCase.longNonLatinName,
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

export const onlyOwnerOrgs: readonly DeletionRefusalOrg[] = [
  {
    id: world.org.id,
    slug: world.org.slug,
    name: world.org.name,
  },
  {
    id: "org-demo-northwind",
    slug: world.worstCase.org.slug,
    name: world.worstCase.org.name,
  },
];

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
): DeleteAccount {
  return {
    accountId: account.id,
    confirmation: account.email || account.username,
    by: account.email ? "email" : "username",
    freshSignInRequired,
    personal: {
      spaces: 1,
      goals: 2,
      files: 8,
      agents: 1,
      tokens: 1,
      webhooks: 2,
    },
    organizations: [
      {
        id: world.org.id,
        name: world.org.name,
        signIns: new Set(
          sampleRoster.flatMap(({ signsIn }) => signsIn.map(({ id }) => id)),
        ).size,
        tokens: 2,
        agents: sampleRoster.map((record) => {
          const { goalRecords, working, plannedRecords, requests } = activeWork(
            [record],
          );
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

export const deletionStepUpSample = {
  mismatch: `Type ${profileAccount.email || profileAccount.username} to delete your account.`,
  refusal:
    "Your account comes from this server's users file, so it can't be deleted here.",
};

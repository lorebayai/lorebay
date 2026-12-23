import type { Translate } from "@lorebay/ui/messages";

import type { HostRole } from "./host";

/** The two Core org roles in the order every host lists them. */
export function coreRoleList(t: Translate): readonly HostRole[] {
  return [
    {
      id: "admin",
      label: t("web.people.roles.adminLabel"),
      description: t("web.people.roles.adminDescription"),
    },
    {
      id: "member",
      label: t("web.people.roles.memberLabel"),
      description: t("web.people.roles.memberDescription"),
    },
  ];
}

"use client";
import type { HostRole } from "@lorebay/web";
import { PersonRecordView } from "../../../libs/ts/web/src/views/people/members/person-record-view";

const refuseWrite = () =>
  Promise.reject(new Error("No role write in this fixture"));
export function FixtureRoles({
  roles,
  released,
}: {
  roles: readonly HostRole[];
  released: ReadonlySet<string>;
}) {
  return (
    <PersonRecordView
      namespace={{ id: "tenant", slug: "sample-team", name: "Sample team" }}
      viewerId="viewer"
      canManage
      released={released}
      roles={roles}
      member={{
        id: "person",
        username: "pat",
        name: "Pat Example",
        role: "member",
        added_at: "2026-01-01T00:00:00Z",
        removed_at: null,
        left: null,
        agents: 0,
        photo: null,
        sponsoredAgents: [],
      }}
      roleChange={{
        core: refuseWrite,
        host: refuseWrite,
        impactFor: () => {
          throw new Error("No role write in this fixture");
        },
      }}
    />
  );
}

"use client";
import type { HostRole } from "@lorebay/web";
import {
  MembersView,
  PersonRecordView,
  type MembersFilters,
} from "@lorebay/web/views";
import { useState } from "react";

const refuseWrite = () =>
  Promise.reject(new Error("No role write in this fixture"));
export function FixtureRoles({
  roles,
  released,
  filter = false,
  phone = false,
}: {
  roles: readonly HostRole[];
  released: ReadonlySet<string>;
  filter?: boolean;
  phone?: boolean;
}) {
  const [filters, setFilters] = useState<MembersFilters>({ role: "helper" });
  if (filter)
    return (
      <MembersView
        namespace={{ id: "tenant", slug: "sample-team", name: "Sample team" }}
        viewerId="viewer"
        roles={roles}
        released={released}
        members={[]}
        phone={phone}
        filters={filters}
        onFiltersChange={setFilters}
        page={{ number: 1, size: 20, total: 0 }}
        onPageChange={() => undefined}
      />
    );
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

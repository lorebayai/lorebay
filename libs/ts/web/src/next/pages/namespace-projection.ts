import type { DirectorySpace } from "@lorebay/ui/space-card";

import { isMemberSpace, type ListedSpace } from "../../api/spaces";
import { oneOf, pageNumber, type Search, words } from "./query-values";

export interface NamespaceQuery {
  q?: string;
  page: number;
  morePage: number;
  visibility?: "open" | "private" | "archived";
  request?: string;
}

export function namespaceQuery(search: Search): NamespaceQuery {
  return {
    q: words(search.q),
    page: pageNumber(search.page),
    morePage: pageNumber(search.more),
    visibility: oneOf(search.visibility, ["open", "private", "archived"]),
    request: words(search.request),
  };
}

export function namespaceSearch({
  q,
  page,
  morePage,
  visibility,
  request,
}: NamespaceQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (q !== undefined) params.set("q", q);
  if (page > 1) params.set("page", String(page));
  if (morePage > 1) params.set("more", String(morePage));
  if (visibility !== undefined) params.set("visibility", visibility);
  if (request !== undefined) params.set("request", request);
  return params;
}

export function directorySpace(
  space: ListedSpace,
  waiting: number,
  href: string,
  goalHealth?: { goals: DirectorySpace["goals"]; goalCount: number },
): DirectorySpace {
  const member = isMemberSpace(space);
  const counts = "counts" in space ? space.counts : undefined;
  return {
    id: space.id,
    href: member ? href : "",
    name: space.name,
    icon: "layers",
    tint: 1,
    about: "about" in space ? (space.about ?? undefined) : undefined,
    visibility: space.visibility === "private" ? "Private" : "Open",
    joined: member,
    joinable: !member && counts !== undefined,
    people: counts?.people,
    agents: counts?.agents,
    faces: member
      ? space.member_preview.map((person) => person.name)
      : undefined,
    entries: member ? space.counts.knowledge : undefined,
    goals: goalHealth?.goals ?? [],
    goalCount: goalHealth?.goalCount,
    waiting: member ? waiting : 0,
    changed: false,
  };
}

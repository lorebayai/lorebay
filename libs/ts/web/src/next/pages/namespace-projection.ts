import type { DirectorySpace } from "@lorebay/ui/space-card";

import type { MemberSpace } from "../../api/spaces";
import { pageNumber, type Search, words } from "./query-values";

export interface NamespaceQuery {
  q?: string;
  page: number;
  request?: string;
}

export function namespaceQuery(search: Search): NamespaceQuery {
  return {
    q: words(search.q),
    page: pageNumber(search.page),
    request: words(search.request),
  };
}

export function namespaceSearch({
  q,
  page,
  request,
}: NamespaceQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (q !== undefined) params.set("q", q);
  if (page > 1) params.set("page", String(page));
  if (request !== undefined) params.set("request", request);
  return params;
}

export function directorySpace(
  space: MemberSpace,
  waiting: number,
  href: string,
): DirectorySpace {
  return {
    id: space.id,
    href,
    name: space.name,
    icon: "layers",
    tint: 1,
    about: space.about ?? undefined,
    visibility: space.visibility === "private" ? "Private" : "Open",
    joined: true,
    people: space.counts?.people,
    agents: space.counts?.agents,
    entries: space.counts?.knowledge,
    goals: [],
    waiting,
    changed: false,
  };
}

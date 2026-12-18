import { oneOf, pageNumber, type Search, words } from "./query-values";

export interface MembersQuery {
  q?: string;
  role?: string;
  former?: boolean;
  page: number;
}

export function membersQuery(
  search: Search,
  roles: readonly string[],
): MembersQuery {
  return {
    q: words(search.q),
    role: oneOf(search.role, roles),
    former:
      search.former === "true" || search.former === "1" ? true : undefined,
    page: pageNumber(search.page),
  };
}

export function membersSearch({
  q,
  role,
  former,
  page,
}: MembersQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (q !== undefined) params.set("q", q);
  if (role !== undefined) params.set("role", role);
  if (former) params.set("former", "1");
  if (page > 1) params.set("page", String(page));
  return params;
}

export function membersFilterCount(
  query: Pick<MembersQuery, "role" | "former">,
): number {
  return Number(Boolean(query.role)) + Number(Boolean(query.former));
}

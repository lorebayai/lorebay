import { oneOf, pageNumber, type Search, words } from "./query-values";
import type { MembersFilters } from "../../views/people/members/model";

export interface MembersQuery extends MembersFilters {
  page: number;
}

export function membersQuery(
  search: Search,
  roles: readonly string[],
): MembersQuery {
  return {
    q: words(search.q),
    role: oneOf(search.role, roles),
    sort: oneOf(search.sort, ["name", "role"] as const),
    former:
      search.former === "true" || search.former === "1"
        ? true
        : search.former === "false" || search.former === "0"
          ? false
          : undefined,
    page: pageNumber(search.page),
  };
}

export function membersSearch(
  { q, role, sort, former, page }: MembersQuery,
  personId?: string,
): URLSearchParams {
  const params = new URLSearchParams();
  if (q !== undefined) params.set("q", q);
  if (role !== undefined) params.set("role", role);
  if (sort !== undefined) params.set("sort", sort);
  if (former !== undefined) params.set("former", former ? "1" : "0");
  if (page > 1) params.set("page", String(page));
  if (personId !== undefined) params.set("person", personId);
  return params;
}

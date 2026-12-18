import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

export default function MembersPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  return <MembersPageView routeId="members" searchParams={searchParams} />;
}

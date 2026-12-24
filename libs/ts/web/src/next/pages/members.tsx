import { withAreas } from "../messages";
import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

function MembersPage({ searchParams }: { searchParams: Promise<Search> }) {
  return <MembersPageView routeId="members" searchParams={searchParams} />;
}

export default withAreas(["agents", "people", "spaces"], MembersPage);

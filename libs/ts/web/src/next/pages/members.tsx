import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

export const generateMetadata = pageTitleMetadata(
  "web.shell.pageNames.members",
);

function MembersPage({ searchParams }: { searchParams: Promise<Search> }) {
  return <MembersPageView routeId="members" searchParams={searchParams} />;
}

export default withAreas(["agents", "people", "spaces"], MembersPage);

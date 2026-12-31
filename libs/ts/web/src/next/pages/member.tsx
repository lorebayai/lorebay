import { withAreas } from "../messages";
import { pageTitleMetadata } from "../page-metadata";
import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

export const generateMetadata = pageTitleMetadata("members");

async function MemberPage({
  params,
  searchParams,
}: {
  params: Promise<{ username: string }>;
  searchParams: Promise<Search>;
}) {
  const { username } = await params;
  return (
    <MembersPageView
      routeId="member"
      username={username}
      searchParams={searchParams}
    />
  );
}

export default withAreas(
  ["agents", "people", "spaces", "web.changeSummary"],
  MemberPage,
);

import { withAreas } from "../messages";
import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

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

export default withAreas(["agents", "people", "spaces"], MemberPage);

import { MembersPageView } from "./members-page";
import type { Search } from "./query-values";

export default async function MemberPage({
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

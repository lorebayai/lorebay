import { readFixturePage } from "../../../../../fixture-page";
export default function Page({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  return readFixturePage("fixture_namespace_settings", searchParams);
}

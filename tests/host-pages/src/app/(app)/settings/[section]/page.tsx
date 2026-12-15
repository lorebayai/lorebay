import { readFixturePage } from "../../../../fixture-page";
import { getConfig } from "../../../../server/config";
export default function Page({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  return readFixturePage(
    getConfig().WEB__FIXTURE__VARIANT === "settings"
      ? "fixture_person_settings"
      : "fixture_page",
    searchParams,
  );
}

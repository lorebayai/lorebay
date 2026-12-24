import { endpoint } from "@lorebay/web/api";
import { Messages } from "@lorebay/web/next/messages";
import {
  call,
  gate,
  readDiscovery,
  pageNamespace,
  requestAddress,
  DrawnNamespace,
} from "@lorebay/web/server";
import { FixtureSettings, FixtureDirectory } from "./fixture-settings";
import { LinkNoticeView, SettingsSection } from "@lorebay/web/shell";
import { z } from "zod";
import { FixtureRoles } from "./fixture-roles";
import { host } from "./host";
import {
  createPageRoutes,
  isRouteId,
  matchRoute,
  relativeWebPath,
} from "@lorebay/web/routes";
import { notFound } from "next/navigation";
import Link from "next/link";

const payload = endpoint({
  method: "GET",
  path: "/v1/fixture",
  surface: "fixture_surface",
  caller: "web_session",
  input: z.object({}),
  answer: z.object({ counter: z.number() }),
});
const extra = endpoint({
  ...payload,
  path: "/v1/fixture/extra",
  surface: "fixture_extra",
});

export default async function FixturePage({
  searchParams,
}: {
  searchParams: Promise<Record<string, string | string[] | undefined>>;
}) {
  return readFixturePage(searchParams);
}

export async function readFixturePage(
  searchParams: Promise<Record<string, string | string[] | undefined>>,
) {
  const address = await requestAddress();
  const match = matchRoute(
    relativeWebPath(host.bases.web, new URL(address, host.bases.web).pathname),
    createPageRoutes(host.routes, {}),
  );
  if (!match || isRouteId(match.id)) notFound();
  const id = match.id;
  const query = await searchParams;
  const access = await gate(query.unknown === "1" ? "unknown_fixture" : id);
  const settings = host.routes.some(
    (entry) => entry.id === id && /\/settings(?:\/|$)/u.test(entry.path),
  );
  if (access.kind === "notice") {
    const notice = (
      <LinkNoticeView
        address={access.address}
        frame="shell"
        settings={settings}
      />
    );
    return settings ? (
      <SettingsSection
        title={
          id === "fixture_person_settings"
            ? "Working hours"
            : id === "fixture_namespace_settings"
              ? "Calendars"
              : "Directory"
        }
      >
        {notice}
      </SettingsSection>
    ) : (
      notice
    );
  }
  if (!access.viewer) return <FixtureDirectory />;
  // Stands for a Host's page that reads the API right after `gate` and handles no refusal.
  if (query.bare === "1") await call(payload, {});
  const namespace = await pageNamespace();
  const discovery = await readDiscovery();
  const answer = await call(payload, {});
  const additional = discovery.surfaces.includes("fixture_extra")
    ? await call(extra, {})
    : null;
  const content = (
    <section
      id="fixture"
      data-page-reads={answer.counter}
      data-extra-reads={additional?.counter ?? "Off"}
    >
      <DrawnNamespace id={namespace.id} address={await requestAddress()} />
      {additional && <span id="fixture-extra" aria-hidden="true" />}
      {id === "fixture_page" && !settings && <FixtureDirectory />}
      {(match.params.space ||
        (id === "fixture_page" &&
          host.routes.some(
            (entry) => entry.id === "fixture_person_settings",
          ))) && (
        <Link prefetch={false} href={host.bases.web + "/settings/profile"}>
          Profile
        </Link>
      )}
      {id === "fixture_page" &&
        host.routes.some((entry) => entry.id === "fixture_person_settings") && (
          <Link
            prefetch={false}
            href={host.bases.web + "/settings/working-hours"}
          >
            Working hours
          </Link>
        )}
      {(query.roles === "1" || query.roles === "filter") && (
        <Messages areas={["agents", "people", "spaces"]}>
          <FixtureRoles
            roles={host.roles("en")}
            released={new Set(discovery.surfaces)}
            filter={query.roles === "filter"}
            phone={query.phone === "1"}
          />
        </Messages>
      )}
    </section>
  );
  return id === "fixture_page" ? (
    settings ? (
      <FixtureSettings section="directory">{content}</FixtureSettings>
    ) : (
      content
    )
  ) : (
    <FixtureSettings
      section={
        id === "fixture_namespace_settings"
          ? namespace.permissions.has("fixture_settings")
            ? "calendars"
            : "language"
          : match.params.section === "working-hours"
            ? "working-hours"
            : "language"
      }
    >
      {content}
    </FixtureSettings>
  );
}

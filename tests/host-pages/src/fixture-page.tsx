import { endpoint } from "@lorebay/web/api";
import {
  call,
  gate,
  readDiscovery,
  pageNamespace,
  requestAddress,
  DrawnNamespace,
} from "@lorebay/web/server";
import { FixtureSettings } from "./fixture-settings";
import { LinkNoticeView, SettingsSection } from "@lorebay/web/shell";
import { z } from "zod";
import { FixtureRoles } from "./fixture-roles";
import { host } from "./host";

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
  return readFixturePage("fixture_page", searchParams);
}

export async function readFixturePage(
  id: string,
  searchParams: Promise<Record<string, string | string[] | undefined>>,
) {
  const query = await searchParams;
  const access = await gate(query.unknown === "1" ? "unknown_fixture" : id);
  const settings = host.routes.some(
    (entry) => entry.id === id && /\/settings(?:\/|$)/u.test(entry.path),
  );
  if (access.kind === "notice") {
    const notice = <LinkNoticeView address={access.address} frame="shell" />;
    return settings ? (
      <SettingsSection title="Settings" unavailable>
        {notice}
      </SettingsSection>
    ) : (
      notice
    );
  }
  if (!access.viewer) return <h1>Host page</h1>;
  const namespace = await pageNamespace();
  const discovery = await readDiscovery();
  const answer = await call(payload, {});
  const additional = discovery.surfaces.includes("fixture_extra")
    ? await call(extra, {})
    : null;
  const content = (
    <section id="fixture">
      <DrawnNamespace id={namespace.id} address={await requestAddress()} />
      {id === "fixture_page" && <h1>Host page</h1>}
      <p>Page reads: {answer.counter}</p>
      <p>Extra reads: {additional?.counter ?? "Off"}</p>
      {(query.roles === "1" || query.roles === "filter") && (
        <FixtureRoles
          roles={host.roles}
          released={new Set(discovery.surfaces)}
          filter={query.roles === "filter"}
          phone={query.phone === "1"}
        />
      )}
    </section>
  );
  return id === "fixture_page" ? (
    settings ? (
      <SettingsSection title="Host page" hideHeading>
        {content}
      </SettingsSection>
    ) : (
      content
    )
  ) : (
    <FixtureSettings>{content}</FixtureSettings>
  );
}

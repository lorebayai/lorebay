import { host } from "@host";
import { getTranslations } from "next-intl/server";
import { notFound } from "next/navigation";

import { liveSlug } from "../../live/scope";
import { gate } from "../../server/gate";
import { readConnectorCopy } from "../../tables/connector";
import { ConnectorView } from "../../views/agents/joining/connector-view";
import {
  AuthLinkNotice,
  authPageMetadata,
  authRequest,
  singleQuery,
  withAuthPageRetry,
} from "../auth/auth-page";
import { SignedOutLanguage } from "../auth/signed-out-language";
import { withAreas } from "../messages";

export const generateMetadata = authPageMetadata("connector");

const canonicalUuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/u;

const Page = withAuthPageRetry(async function ConnectorPage({
  params,
}: {
  params: Promise<{ tool: string }>;
}) {
  const access = await gate("connector");
  if (access.kind === "notice") return <AuthLinkNotice access={access} />;

  const { tool } = await params;
  const copy = readConnectorCopy(tool, await getTranslations());
  if (!copy) notFound();

  const { url } = await authRequest();
  const namespace = liveSlug.safeParse(
    singleQuery(url.searchParams, "namespace"),
  );
  const id = singleQuery(url.searchParams, "id");
  const address =
    namespace.success && id && canonicalUuid.test(id)
      ? `${host.bases.mcp.replace(/\/+$/u, "")}/${namespace.data}/${id}`
      : undefined;

  return (
    <SignedOutLanguage show={!access.viewer}>
      <ConnectorView
        state="ready"
        title={copy.title}
        name={copy.name}
        address={address}
        settings={copy.settings}
        diagrams={copy.diagrams}
      />
    </SignedOutLanguage>
  );
});

export default withAreas(
  ["web.account", "web.agentPages", "agents", "web.connectAi"],
  Page,
);

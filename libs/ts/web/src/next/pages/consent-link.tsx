import { authPageMetadata } from "../auth/auth-page";
import { withAreas } from "../messages";
import { ConsentPageContent } from "./consent";

export const generateMetadata = authPageMetadata("consent");

async function ConsentLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const { token } = await params;
  return <ConsentPageContent token={token} />;
}

export default withAreas(
  ["account", "accountAccess", "agents"],
  ConsentLinkPage,
);

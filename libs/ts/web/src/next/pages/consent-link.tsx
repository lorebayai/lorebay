import { withAreas } from "../messages";
import { ConsentPageContent } from "./consent";

export { generateMetadata } from "../auth/auth-page";

async function ConsentLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const { token } = await params;
  return <ConsentPageContent token={token} />;
}

export default withAreas(["account", "agents"], ConsentLinkPage);

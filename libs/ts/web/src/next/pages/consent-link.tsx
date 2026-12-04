import { ConsentPageContent } from "./consent";

export { generateMetadata } from "../auth/auth-page";

export default async function ConsentLinkPage({
  params,
}: {
  params: Promise<{ token: string }>;
}) {
  const { token } = await params;
  return <ConsentPageContent token={token} />;
}

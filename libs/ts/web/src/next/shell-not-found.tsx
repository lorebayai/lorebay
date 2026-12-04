import { host } from "@host";

import { routePath } from "../routes";
import { webAddress } from "../server/address";
import { UnknownAddress } from "./unknown-address";

export default function ShellNotFoundPage() {
  return (
    <UnknownAddress start={webAddress(host.bases, routePath("start")).href} />
  );
}

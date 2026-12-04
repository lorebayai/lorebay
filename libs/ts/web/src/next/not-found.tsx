import { host } from "@host";

import { routePath } from "../routes";
import { webAddress } from "../server/address";
import { UnknownAddress } from "./unknown-address";

export default function NotFoundPage() {
  return (
    <UnknownAddress
      start={webAddress(host.bases, routePath("start")).href}
      outside="standalone"
    />
  );
}

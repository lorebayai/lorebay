import { host } from "@host";

import { routePath } from "../routes";
import { webAddress } from "../server/address";
import { SettingsUnavailable } from "../shell/settings-section";
import { UnknownAddress } from "./unknown-address";

export default function ShellNotFoundPage() {
  return (
    <SettingsUnavailable>
      <UnknownAddress start={webAddress(host.bases, routePath("start")).href} />
    </SettingsUnavailable>
  );
}

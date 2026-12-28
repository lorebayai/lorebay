import { coreConfig } from "./src/config";
import { lorebayd } from "./src/lorebayd/target";

const installed = {
  ...lorebayd,
  bases: "https://deploy.lorebay.test",
  cli: "/usr/local/bin/lorebay",
  authority: { certificateFile: "/inputs/authority.pem" },
};

export default {
  ...coreConfig({
    core: installed,
    host: installed,
    specs: "./src/installed",
  }),
  // This journey needs a private database-accounts server, absent from installed targets.
  grepInvert:
    /web\/account\/accounts: delete from the CLI through the step-up page$/u,
};

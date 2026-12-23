import { coreConfig } from "./src/config";
import { lorebayd } from "./src/lorebayd/target";

const installed = {
  ...lorebayd,
  bases: "https://deploy.lorebay.test",
  cli: "/usr/local/bin/lorebay",
  authority: { certificateFile: "/inputs/authority.pem" },
};

export default coreConfig({
  core: installed,
  host: installed,
  specs: "./src/installed",
});

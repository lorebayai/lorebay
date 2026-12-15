import { coreConfig } from "./src/config";
import { lorebayd } from "./src/lorebayd/target";

const config = coreConfig({
  core: lorebayd,
  host: lorebayd,
  specs: "./src/host-pages",
});
export default {
  ...config,
  projects: config.projects?.map((project) =>
    project.name === "host" ? { ...project, use: {} } : project,
  ),
};

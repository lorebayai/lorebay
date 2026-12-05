import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";

export function sampleFileAddress({
  space,
  directory,
  name,
}: (typeof world.files)[number]) {
  return routePath("file", {
    namespace: world.org.slug,
    space,
    path: `${directory}/${name}`,
  });
}

import { routePath } from "../routes";
import { sampleBases } from "./ways-in";
import { world } from "@lorebay/ui/story-data";

const shortTokens: Readonly<Record<string, string>> = {
  "T-19": "9kd3mx2q",
  "T-29": "7hm2qd4w",
  "T-33": "8nz4hd7e",
  "T-41": "4qm8vx3d",
  "T-45": "5pg7cm3w",
  "T-46": "6pk9th3v",
  "T-47": "7fj5nc2x",
  "T-85": "8hg2dv5m",
  "T-86": "3mv6th8j",
};

export function taskAddress({ key, space }: { key: string; space: string }) {
  return routePath("task", { namespace: world.org.slug, space, key });
}

export function taskShortLink(key: string): string {
  const token = shortTokens[key];
  return token ? sampleBases.web + routePath("task_link", { token }) : "";
}

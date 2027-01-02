import "server-only";
import { getHostConfig } from "@lorebay/web/server";
import { z } from "zod";

export const environment = z.object({
  WEB__FIXTURE__VARIANT: z
    .enum([
      "rail",
      "any",
      "signed_out",
      "permission",
      "mode",
      "static",
      "space_mode",
      "settings",
      "second-step",
      "second-step-plain",
      "hosted",
    ])
    .default("rail"),
});
export function getConfig() {
  return getHostConfig(environment);
}

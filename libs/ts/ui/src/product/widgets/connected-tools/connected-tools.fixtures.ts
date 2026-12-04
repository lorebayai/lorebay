import {
  connectionSamples as records,
  worstConnectionSamples,
} from "../../story-data/connection-examples";
import type { ConnectedToolsProps } from "./connected-tools";

export const storyConnectedToolsHome = { records } satisfies Pick<
  ConnectedToolsProps,
  "records"
>;
export const storyConnectedToolsGallery = { records, size: "M" } satisfies Pick<
  ConnectedToolsProps,
  "records" | "size"
>;

export const storyConnectedToolsWorstCase = worstConnectionSamples;

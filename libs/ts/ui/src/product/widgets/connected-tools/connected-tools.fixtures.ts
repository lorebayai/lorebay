import {
  connectionSamples as records,
  worstConnectionSamples,
} from "../../story-data/connection-examples";
import type { ConnectedToolsProps } from "./connected-tools";

export const storyConnectedToolsHome = { records } satisfies Pick<
  ConnectedToolsProps,
  "records"
>;
export const storyConnectedToolsWorstCase = worstConnectionSamples;

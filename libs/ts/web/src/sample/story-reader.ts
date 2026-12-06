import { createContext, useContext } from "react";
import type { SignedInStoryReader } from "./space-story-route";

export type StoryReader = Pick<SignedInStoryReader, "viewer" | "access"> & {
  writable: boolean;
  lifecycleWritable?: boolean;
  namespaceHeld: boolean;
  spaceId?: string;
  signedIn?: SignedInStoryReader;
};

export const RoutedReader = createContext<StoryReader | undefined>(undefined);

export function useSpaceStoryReader() {
  return useContext(RoutedReader);
}

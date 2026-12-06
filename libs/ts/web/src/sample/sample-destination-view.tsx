import { useContext } from "react";
import { FrameWebBase } from "../shell/app-frame";
import { settingsCompactViewport } from "../shell/settings-frame";
import { useMedia } from "@lorebay/ui/goal-live-road";
import {
  changeStoryVisit,
  packageRouteAddress,
  sampleRouteAddress,
  type DestinationFrame,
  type DestinationOrigin,
} from "./sample-destination";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { sampleReader } from "./story-account";

export default function SampleDestinationView({
  owner,
  address,
  frame,
  origin,
}: {
  owner: string;
  address?: string;
  frame: DestinationFrame;
  origin?: DestinationOrigin;
}) {
  const base = useContext(FrameWebBase);
  const namespace = (
    packageRouteAddress(frame.namespace.href, {}) ??
    sampleRouteAddress(base, frame.namespace.href, {})
  )?.params.namespace;
  const shared = useSpaceStorySession();
  const [, navigate] = useSpaceStoryNavigation();
  const inherited = useSpaceStoryReader();
  const phone = useMedia(settingsCompactViewport);
  const signedIn =
    origin?.signedIn ??
    inherited?.signedIn ??
    sampleReader(
      frame.viewer,
      origin?.access ?? inherited?.access,
      frame.spaceId,
    );
  return (
    <SpaceStoryDestination
      retainedOwner={owner}
      href={address}
      retainedNamespace={namespace}
      phone={origin?.phone ?? phone}
      released={frame.released}
      restrictedTo={frame.restrictedTo}
      signedIn={signedIn}
      readOnly={inherited?.namespaceHeld}
      session={origin?.session ?? shared}
      navigate={
        address
          ? navigate
          : (href, replace) => {
              changeStoryVisit(owner, href, { retain: false, replace });
            }
      }
      onBack={() => {
        history.back();
      }}
    />
  );
}

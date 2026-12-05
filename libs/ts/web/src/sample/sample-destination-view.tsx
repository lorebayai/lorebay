import { settingsCompactViewport } from "../shell/settings-frame";
import { useMedia } from "@lorebay/ui/goal-live-road";
import {
  changeStoryVisit,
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
      retainedNamespace={frame.namespace.href.split("/")[1]}
      phone={origin?.phone ?? phone}
      released={frame.released}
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

import { routePath } from "../routes";
import { tokenFindingGoal } from "./goal-findings";
import { goalAddress } from "./space-goals";
import {
  SpaceStoryDestination,
  useSpaceStoryNavigation,
  useSpaceStorySession,
} from "./space-story-route";

export function GoalAddressStory({
  href,
  phone,
}: {
  href: string;
  phone: boolean;
}) {
  const session = useSpaceStorySession([]);
  const [destination, navigate] = useSpaceStoryNavigation();
  return (
    <SpaceStoryDestination
      href={destination ?? href}
      phone={phone}

      session={session}
      navigate={navigate}
      onBack={() => {
        navigate(
          routePath("goals", { namespace: "rowanfield", space: "crew" }),
        );
      }}
    />
  );
}

export const tokenAddress = goalAddress("crew", tokenFindingGoal.key);

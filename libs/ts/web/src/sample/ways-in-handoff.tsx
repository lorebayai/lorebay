import { AddressHandoff } from "./ways-in-address-story";
import type { WaysInStoryProps } from "./ways-in-story";
import { waysInAddresses } from "./ways-in";
import { waysInIdentity } from "./ways-in-destination";

export const renderWaysInHandoff: NonNullable<
  WaysInStoryProps["renderHandoff"]
> = (handoff) => (
  <AddressHandoff
    href={handoff.entry.returnTo ?? waysInAddresses.link}
    identity={waysInIdentity(
      handoff.fixture,
      handoff.entry.email,
      handoff.name,
      handoff.authMethod,
    )}
  />
);

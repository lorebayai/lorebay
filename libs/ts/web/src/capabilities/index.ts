import {
  surfaces,
  type Capabilities,
  type Discovery,
  type Surface,
} from "../api/discovery";

/** The release gates discovery lists that the shared web knows. */
export function releasedSurfaces(
  discovery: Pick<Discovery, "surfaces">,
): ReadonlySet<Surface> {
  const listed = new Set(discovery.surfaces);
  return new Set(surfaces.filter((surface) => listed.has(surface)));
}

/** Whether the server released `surface`; nothing is released by default. */
export function isReleased(
  surface: Surface,
  released: ReadonlySet<Surface>,
): boolean {
  return released.has(surface);
}

/** Whether sign-up is offered, an invite-only server offering it through a setup link alone. */
export function signUpOffered(
  discovery: { capabilities: Pick<Capabilities, "sign_up"> },
  setup: boolean,
): boolean {
  const policy = discovery.capabilities.sign_up;
  return Boolean(
    policy && policy !== "closed" && (policy !== "invite_only" || setup),
  );
}

/** Whether a notifier delivers email, which email settings, the digest and their example need. */
export function emailOffered(
  capabilities: Pick<Capabilities, "notifier_channels">,
): boolean {
  return capabilities.notifier_channels.includes("email");
}

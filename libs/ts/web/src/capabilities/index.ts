import {
  type Capabilities,
  type Discovery,
  type Surface,
} from "../api/discovery";

/** Every release gate discovery lists, including the host's own. */
export function releasedSurfaces(
  discovery: Pick<Discovery, "surfaces">,
): ReadonlySet<string> {
  return new Set(discovery.surfaces);
}

/** Whether the server released `surface`; nothing is released by default. */
export function isReleased(
  surface: Surface,
  released: ReadonlySet<string>,
): boolean {
  return released.has(surface);
}

export function hasAppearanceSettings(
  released: ReadonlySet<string>,
  multipleLanguages = false,
): boolean {
  return (
    released.has("web") && (released.has("appearance") || multipleLanguages)
  );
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

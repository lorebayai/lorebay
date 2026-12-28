/** The steps a fresh sign-in can name, sent as Sign in's `for`; any other gets the general title. */
export const freshSignInSteps = [
  "export",
  "delete-account",
  "change-email",
  "change-password",
  "two-step",
  "token",
  "delete-organization",
  "leave-organization",
  "invite-people",
] as const;

export type FreshSignInStep = (typeof freshSignInSteps)[number];

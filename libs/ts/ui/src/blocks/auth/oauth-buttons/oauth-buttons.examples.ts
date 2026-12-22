import type { SignInProvider } from "./oauth-buttons";
import { presetSignInProvider } from "./provider-presets";

export const sampleProviders: readonly SignInProvider[] = [
  presetSignInProvider("google"),
  presetSignInProvider("github"),
].filter((provider): provider is SignInProvider => provider !== undefined);

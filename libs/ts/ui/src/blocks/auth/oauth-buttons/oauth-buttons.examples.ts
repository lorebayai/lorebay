import type { SignInProvider } from "./oauth-buttons";
// Provider brand guidelines call for the official marks, unchanged apart from cropping.
import githubBlack from "./github-invertocat-black.svg";
import githubWhite from "./github-invertocat-white.svg";
import googleG from "./google-g.png";

export const sampleProviders: readonly SignInProvider[] = [
  { id: "google", name: "Google", logo: googleG },
  {
    id: "github",
    name: "GitHub",
    logo: { light: githubBlack, dark: githubWhite },
  },
];

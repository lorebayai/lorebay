import type { SignInProvider } from "./oauth-buttons";
// Provider brand guidelines call for the official marks, unchanged apart from cropping.
import githubBlack from "./github-invertocat-black.svg";
import githubWhite from "./github-invertocat-white.svg";
import googleG from "./google-g.png";

const presets: Readonly<Record<string, SignInProvider>> = {
  google: { id: "google", name: "Google", logo: googleG },
  github: {
    id: "github",
    name: "GitHub",
    logo: { light: githubBlack, dark: githubWhite },
  },
};

export function presetSignInProvider(id: string): SignInProvider | undefined {
  return Object.hasOwn(presets, id) ? presets[id] : undefined;
}

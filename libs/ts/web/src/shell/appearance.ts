import type { AppearancePreferences } from "../views/account/accounts/appearance/appearance-view";

export type RootAppearance = {
  theme?: "light" | "dark" | "device";
  motion?: "device" | "less";
  text?: "standard" | "larger";
  underline_links?: boolean;
};

export function appearanceFromApi(
  appearance: RootAppearance,
): AppearancePreferences {
  return {
    theme:
      appearance.theme === "light" || appearance.theme === "dark"
        ? appearance.theme
        : "system",
    lessMotion: appearance.motion === "less",
    largerText: appearance.text === "larger",
    underlineLinks: appearance.underline_links === true,
  };
}

export function appearanceToApi(preferences: AppearancePreferences): {
  theme: "light" | "dark" | "device";
  motion: "device" | "less";
  text: "standard" | "larger";
  underline_links: boolean;
} {
  return {
    theme: preferences.theme === "system" ? "device" : preferences.theme,
    motion: preferences.lessMotion ? "less" : "device",
    text: preferences.largerText ? "larger" : "standard",
    underline_links: preferences.underlineLinks,
  };
}

export function sameAppearance(
  a: AppearancePreferences,
  b: AppearancePreferences,
): boolean {
  return (
    a.theme === b.theme &&
    a.lessMotion === b.lessMotion &&
    a.largerText === b.largerText &&
    a.underlineLinks === b.underlineLinks
  );
}

export function applyRootAppearance(
  root: HTMLElement,
  appearance: RootAppearance,
) {
  if (appearance.theme === "light" || appearance.theme === "dark") {
    root.dataset.theme = appearance.theme;
  } else {
    delete root.dataset.theme;
  }
  if (appearance.motion === "less") {
    root.dataset.motion = "reduce";
  } else {
    delete root.dataset.motion;
  }
  if (appearance.text === "larger") {
    root.dataset.text = "larger";
  } else {
    delete root.dataset.text;
  }
  if (appearance.underline_links) {
    root.dataset.underlineLinks = "";
  } else {
    delete root.dataset.underlineLinks;
  }
}

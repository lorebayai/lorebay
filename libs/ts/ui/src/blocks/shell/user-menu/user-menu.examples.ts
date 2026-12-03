import type { UserMenuLabels, UserMenuMeLabels } from "./user-menu";

export const userMenuLabels: UserMenuLabels = {
  profile: "Profile",
  settings: "Settings",
  help: "Help and shortcuts",
  helpKey: "Question mark",
  signOut: "Sign out",
  theme: "Theme",
  themes: { light: "Light", dark: "Dark", system: "Match my device" },
};

export const userMenuMeLabels: UserMenuMeLabels = {
  navigation: "Me",
  agents: "My agents",
  notifications: "Notifications",
  appearance: "Appearance",
  sessions: "Where you're signed in",
  help: "Help",
  signOut: "Sign out",
  computerOnly: "Tokens and account deletion are on a computer.",
  themes: { light: "Light", dark: "Dark", system: "Match my device" },
  themeChoices: { light: "Light", dark: "Dark", system: "Match my device" },
};

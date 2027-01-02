import { createContext, useContext, useLayoutEffect } from "react";
import type { AppFrameProps } from "../shell/app-frame";
import type { SignedInStoryReader, StorySession } from "./space-story-route";
import { storyAppearance, type StoryAppearance } from "./story-account";

export const StoryAppearanceOwner = createContext(false);

export function storyFrameAppearance(
  session: StorySession,
  reader: SignedInStoryReader,
): NonNullable<AppFrameProps["appearance"]> {
  return {
    value: storyAppearance(session, reader).theme,
    onValueChange: (theme) => {
      session.account.updateAppearance(reader, (current) => ({
        ...current,
        theme,
        themeSelected: true,
      }));
    },
  };
}

function setRootStyle(property: string, value: string, important = false) {
  const { style } = document.documentElement;
  const previous = style.getPropertyValue(property);
  const previousPriority = style.getPropertyPriority(property);
  const priority = important ? "important" : previousPriority;
  style.setProperty(property, value, priority);
  const applied = style.getPropertyValue(property);
  return () => {
    if (
      style.getPropertyValue(property) === applied &&
      style.getPropertyPriority(property) === priority
    )
      style.setProperty(property, previous, previousPriority);
  };
}

export function scaleStoryRootText(factor = 1.25) {
  const base = getComputedStyle(document.documentElement).fontSize;
  return setRootStyle("font-size", `calc(${base} * ${String(factor)})`, true);
}

export function useStoryAppearanceEffects(preferences?: StoryAppearance) {
  const owned = useContext(StoryAppearanceOwner);
  const active = owned ? undefined : preferences;
  const theme = active?.themeSelected ? active.theme : undefined;
  const lessMotion = active?.lessMotion;
  const largerText = active?.largerText;
  const underlineLinks = active?.underlineLinks;

  useLayoutEffect(() => {
    if (!theme) return;
    const root = document.documentElement;
    const previous = root.dataset.theme;
    const applied = theme === "system" ? undefined : theme;
    if (applied === undefined) delete root.dataset.theme;
    else root.dataset.theme = applied;
    return () => {
      if (root.dataset.theme !== applied) return;
      if (previous === undefined) delete root.dataset.theme;
      else root.dataset.theme = previous;
    };
  }, [theme]);

  useLayoutEffect(() => {
    if (!lessMotion) return;
    const root = document.documentElement;
    const accountMotion = "data-account-less-motion";
    const bookMotion = "data-storybook-reduced-motion";
    const previousAccount = root.getAttribute(accountMotion);
    const previousMotion = root.dataset.motion;
    const bookReduced = root.hasAttribute(bookMotion);
    root.setAttribute(accountMotion, "");
    root.dataset.motion = "reduce";
    return () => {
      if (previousAccount === null) root.removeAttribute(accountMotion);
      else root.setAttribute(accountMotion, previousAccount);
      if (root.hasAttribute(bookMotion) || previousAccount !== null)
        root.dataset.motion = "reduce";
      else if (root.dataset.motion === "reduce") {
        if (
          previousMotion === undefined ||
          (previousMotion === "reduce" && bookReduced)
        )
          delete root.dataset.motion;
        else root.dataset.motion = previousMotion;
      }
    };
  }, [lessMotion]);

  useLayoutEffect(() => {
    if (!largerText) return;
    return scaleStoryRootText();
  }, [largerText]);

  useLayoutEffect(() => {
    if (underlineLinks) return setRootStyle("--link-decoration", "underline");
  }, [underlineLinks]);
}

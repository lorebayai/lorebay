"use client";

import { DiffCells } from "@lorebay/ui/diff-view";
import { LongToastDuration } from "@lorebay/ui/toast";
import { createContext, useContext, type ReactNode } from "react";

import { defaultWebSettings, type WebSettings } from "../web-settings";

const WebSettingsContext = createContext<WebSettings>(defaultWebSettings);

export function WebSettingsProvider({
  value,
  children,
}: {
  value: WebSettings;
  children: ReactNode;
}) {
  return (
    <WebSettingsContext.Provider value={value}>
      <LongToastDuration.Provider value={value.forms.toastMs}>
        <DiffCells.Provider value={value.forms.diffCells}>
          {children}
        </DiffCells.Provider>
      </LongToastDuration.Provider>
    </WebSettingsContext.Provider>
  );
}

export function useWebSettings(): WebSettings {
  return useContext(WebSettingsContext);
}

"use client";

import {
  createContext,
  useContext,
  useLayoutEffect,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import type { AddPeopleForm } from "../../../../slots";

export interface AddPeopleHost {
  readonly form: AddPeopleForm;
  /** Where Add sits in the dialog's actions. */
  readonly actionSlot: HTMLElement | null;
  /** Hides Add until the returned release runs. */
  readonly takeAction: () => () => void;
}

export const AddPeopleHostContext = createContext<AddPeopleHost | null>(null);

function useAddPeopleHost(): AddPeopleHost {
  const host = useContext(AddPeopleHostContext);
  if (!host) throw new Error("Add people's form is read only in its dialog");
  return host;
}

/** Add people's state, for a fill drawn while the lookup has no selected member. */
export function useAddPeopleForm(): AddPeopleForm {
  return useAddPeopleHost().form;
}

/** Draws a fill's button where the dialog's Add sits. */
export function AddPeopleAction({ children }: { children: ReactNode }) {
  const { actionSlot, takeAction } = useAddPeopleHost();
  useLayoutEffect(takeAction, [takeAction]);
  return actionSlot && createPortal(children, actionSlot);
}

import { findProvider } from "../../../brand/vendor-mark/vendors";
import type { SignInProvider } from "./oauth-buttons";

export function presetSignInProvider(id: string): SignInProvider | undefined {
  const provider = findProvider(id);
  return provider && { id: provider.id, name: provider.name };
}

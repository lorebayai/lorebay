"use client";

import { usePathname } from "next/navigation";

import { matchRoute } from "../../routes";
import { AccountSkeleton } from "../../views/account/accounts/account-page";
import { ProfileLoading } from "../../views/account/accounts/profile/profile-view";
import { PersonalSection } from "./personal-section";

export default function PersonalSettingsLoadingPage() {
  const pathname = usePathname();
  const match = matchRoute(pathname);
  const isSecurity = match?.id === "settings_security";
  return (
    <PersonalSection title={isSecurity ? "Sign-in & security" : "Profile"}>
      {({ compact }) =>
        isSecurity ? (
          <AccountSkeleton screen="sign-in-and-security" compact={compact} />
        ) : (
          <ProfileLoading rows={compact ? 3 : 4} />
        )
      }
    </PersonalSection>
  );
}

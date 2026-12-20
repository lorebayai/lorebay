import type { SetupLinkRefusal } from "./setup-link-view";

export function setupLinkRefusal(
  code: string,
  detail?: string,
): SetupLinkRefusal | undefined {
  switch (code) {
    case "not_found.generic":
      return { state: "ended" };
    case "setup_link.ended":
      return { state: "ended", sentence: detail };
    case "setup_link.not_offered":
      return { state: "not_offered", sentence: detail };
    case "tenant.personal_namespace":
      return { state: "personal_namespace", sentence: detail };
  }
}

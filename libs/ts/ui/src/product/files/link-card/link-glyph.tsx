import { FileText, Link as LinkIcon } from "lucide-react";
import { SignInProviderMark } from "../../../blocks/auth/oauth-buttons";
import githubBlack from "../../../blocks/auth/oauth-buttons/github-invertocat-black.svg";
import githubWhite from "../../../blocks/auth/oauth-buttons/github-invertocat-white.svg";
import { Icon } from "../../../icon";
import styles from "./link-glyph.module.css";

function onHost(host: string, name: string) {
  return host === name || host.endsWith(`.${name}`);
}

/** The glyph for the address's host; words recorded with a link never pick it. */
export function LinkGlyph({ href }: { href: string }) {
  const url = URL.parse(href);
  const web = url?.protocol === "http:" || url?.protocol === "https:";
  // A trailing dot names the same host.
  const host = web ? url.hostname.replace(/\.$/, "") : "";
  if (onHost(host, "github.com")) {
    return (
      <SignInProviderMark
        logo={{ light: githubBlack, dark: githubWhite }}
        className={styles.mark}
      />
    );
  }
  const document = ["docs.google.com", "sharepoint.com"].some((name) =>
    onHost(host, name),
  );
  return <Icon icon={document ? FileText : LinkIcon} />;
}

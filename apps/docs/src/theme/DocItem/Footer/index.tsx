import type { ReactNode } from "react";
import Translate from "@docusaurus/Translate";
import { useDocsSidebar } from "@docusaurus/plugin-content-docs/client";
import useDocusaurusContext from "@docusaurus/useDocusaurusContext";
import Footer from "@theme-original/DocItem/Footer";

export default function FooterWrapper(): ReactNode {
  const sidebar = useDocsSidebar();
  const { siteConfig } = useDocusaurusContext();
  const release = siteConfig.customFields?.release;
  const showVersionDocs =
    sidebar?.name === "server" &&
    typeof release === "string" &&
    release.length > 0;

  return (
    <>
      <Footer />
      {showVersionDocs && (
        <p className="docs-version-link">
          <a
            href={`https://github.com/lorebayai/lorebay/tree/v${release}/docs`}
          >
            <Translate id="theme.docs.versionLink">
              Docs for your version
            </Translate>
          </a>
        </p>
      )}
    </>
  );
}

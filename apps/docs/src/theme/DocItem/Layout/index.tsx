import type { ReactNode } from "react";
import { useDoc } from "@docusaurus/plugin-content-docs/client";
import OriginalDocItemLayout from "@theme-original/DocItem/Layout";
import type { Props } from "@theme/DocItem/Layout";
import DocItemPaginator from "@theme/DocItem/Paginator";
import DocVersionBanner from "@theme/DocVersionBanner";
import DocVersionBadge from "@theme/DocVersionBadge";
import DocItemFooter from "@theme/DocItem/Footer";
import DocItemContent from "@theme/DocItem/Content";
import ContentVisibility from "@theme/ContentVisibility";
import ManualHome from "../../../components/ManualHome";
import ManualPartIndex from "../../../components/ManualPartIndex";
import { PART_INDEX_DOC_IDS } from "../../../manual-data";
import styles from "./styles.module.css";

export default function DocItemLayout(props: Props): ReactNode {
  const { metadata } = useDoc();
  const docId = metadata.id;

  if (docId === "index") {
    return (
      <article>
        <ManualHome />
      </article>
    );
  }

  const partId = PART_INDEX_DOC_IDS[docId];
  if (partId) {
    return (
      <article>
        <ManualPartIndex
          partId={partId}
          docId={docId}
          fallbackTitle={metadata.title}
        />
      </article>
    );
  }

  if (docId.startsWith("reference/")) {
    return <OriginalDocItemLayout {...props} />;
  }

  return (
    <div className={styles.readingPage} data-reading-page="">
      <ContentVisibility metadata={metadata} />
      <DocVersionBanner />
      <article>
        <DocVersionBadge />
        <DocItemContent>{props.children}</DocItemContent>
        <DocItemFooter />
      </article>
      <DocItemPaginator />
    </div>
  );
}

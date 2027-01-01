import type { ReactNode } from "react";
import { useDoc } from "@docusaurus/plugin-content-docs/client";
import OriginalDocItemLayout from "@theme-original/DocItem/Layout";
import type { Props } from "@theme/DocItem/Layout";
import ManualHome from "../../../components/ManualHome";
import ManualPartIndex from "../../../components/ManualPartIndex";
import { PART_INDEX_DOC_IDS } from "../../../manual-data";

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

  return <OriginalDocItemLayout {...props} />;
}

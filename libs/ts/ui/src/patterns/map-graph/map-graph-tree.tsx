import { useLocale, useTranslations } from "#translator";
import { CircleDashed } from "lucide-react";
import { Fragment, useId, type ReactNode } from "react";
import { formats, type Formats } from "../../format";
import { Icon } from "../../icon";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { InlineOverflow } from "../../styles/inline-overflow";
import { Figure, type FigureTableData } from "../figure";
import {
  mapGraphLabels,
  type MapGraphLabels,
  type MapGraphProps,
} from "./map-graph";
import styles from "./map-graph.module.css";

export interface MapGraphLink {
  id: string;
  /** Drawn in the node, such as "waiting on Dana". */
  label: string;
  /** Decorative, before the label. */
  icon?: ReactNode;
  /** Decorative, beside the label in the outline and at the arrow's end in the graph. */
  mark?: ReactNode;
  /** Drawn beside the mark and read after the label. */
  detail?: string;
}

export interface MapGraphNode {
  id: string;
  title: string;
  /** Decorative. The title names the node. */
  mark?: ReactNode;
  /** A line drawn in quotes. */
  quote?: string;
  detail?: string;
  badges?: readonly string[];
  links?: readonly MapGraphLink[];
  children?: readonly MapGraphNode[];
  /** Drawn under a disclosure below the node. */
  folded?: readonly MapGraphNode[];
  muted?: boolean;
}

export interface MapGraphFooterItem {
  id: string;
  title: string;
  keyLabel?: string;
  detail?: string;
  /** Decorative. */
  mark?: ReactNode;
}

function TreeNode({
  node,
  text,
}: {
  node: MapGraphNode;
  text: MapGraphLabels;
}) {
  const mark = node.mark ?? (node.muted ? <Icon icon={CircleDashed} /> : null);
  const titleParts = node.title.split(" · ");
  const sideLinks = node.links?.filter(
    (link) => link.mark != null || link.detail,
  );

  return (
    <li className={styles.treeNode}>
      <div className={styles.cardRow}>
        <div className={styles.node} data-muted={node.muted || undefined}>
          {mark != null && (
            <span className={styles.nodeMark} aria-hidden="true">
              {mark}
            </span>
          )}
          <span className={styles.text}>
            {titleParts.length === 1 ? (
              <strong>{node.title}</strong>
            ) : (
              <strong className={styles.detail}>
                <span>
                  {titleParts.map((part, index) => (
                    <Fragment key={`${String(index)}-${part}`}>
                      {index > 0 && " "}
                      <span>{part}</span>
                    </Fragment>
                  ))}
                </span>
              </strong>
            )}
            {node.quote && (
              <small className={styles.quote} dir="auto">
                “<bdi>{node.quote}</bdi>”
              </small>
            )}
            {node.links?.map((link) => (
              <small key={link.id} className={styles.linkLabel}>
                {link.icon != null && (
                  <span className={styles.linkIcon} aria-hidden="true">
                    {link.icon}
                  </span>
                )}
                <span className={styles.detail}>
                  <span>
                    {link.label && (
                      <span className={styles.linkWords}>{link.label}</span>
                    )}
                    {(link.mark != null || link.detail) && (
                      <span className={styles.inlineLink} aria-hidden="true">
                        <span>
                          {link.mark}
                          {link.detail && <span>{link.detail}</span>}
                        </span>
                      </span>
                    )}
                  </span>
                  {link.detail && (
                    <VisuallyHidden>, {link.detail}</VisuallyHidden>
                  )}
                </span>
              </small>
            ))}
            {node.detail && <small>{node.detail}</small>}
            {node.badges?.map((badge, index) => (
              <small key={`${String(index)}-${badge}`} className={styles.badge}>
                {badge}
              </small>
            ))}
          </span>
        </div>
        {sideLinks && sideLinks.length > 0 && (
          <div className={styles.links} aria-hidden="true">
            {sideLinks.map((link) => (
              <span key={link.id} className={styles.link}>
                {link.mark}
                {link.detail && (
                  <small className={styles.linkAge}>
                    <bdi>{link.detail}</bdi>
                  </small>
                )}
              </span>
            ))}
          </div>
        )}
      </div>
      {node.folded && node.folded.length > 0 && (
        <div className={styles.treeMore}>
          <details>
            <summary>
              <span className={styles.showMore}>
                {text.more(node.folded.length)}
              </span>
              <span className={styles.showFewer}>{text.fewer}</span>
            </summary>
            <ul className={styles.tree} role="list">
              {node.folded.map((child) => (
                <TreeNode key={child.id} node={child} text={text} />
              ))}
            </ul>
          </details>
        </div>
      )}
      {node.children && node.children.length > 0 && (
        <ul className={styles.tree} role="list">
          {node.children.map((child) => (
            <TreeNode key={child.id} node={child} text={text} />
          ))}
        </ul>
      )}
    </li>
  );
}

function treeRows(
  nodes: readonly MapGraphNode[],
  list: Formats["list"],
  parent: readonly string[] = [],
): FigureTableData["rows"] {
  return nodes.flatMap((node) => {
    const path = [...parent, node.id];
    return [
      {
        id: JSON.stringify(path),
        cells: {
          name: node.title,
          detail: [node.quote, node.detail, ...(node.badges ?? [])]
            .filter(Boolean)
            .join(" · "),
          links: node.links
            ? list(
                node.links.map(({ label, detail }) =>
                  list([label, detail].filter(Boolean) as string[], "comma"),
                ),
                "comma",
              )
            : undefined,
        },
      },
      ...treeRows(node.folded ?? [], list, [...path, "folded"]),
      ...treeRows(node.children ?? [], list, [...path, "children"]),
    ];
  });
}

export function TreeLevels({
  levels,
  root,
  variant = "graph",
  labels,
  nodes,
  footer,
  ...figure
}: Extract<MapGraphProps, { levels: "tree" }>) {
  const footerId = useId();
  const first = nodes[0];
  const emptyTree =
    nodes.length === 1 &&
    first?.muted &&
    !first.children?.length &&
    !first.folded?.length;
  const t = useTranslations();
  const locale = useLocale();
  const text = { ...mapGraphLabels(t), ...labels };
  const table: FigureTableData | undefined =
    variant === "graph" && (nodes.length > 0 || !!footer?.items.length)
      ? {
          caption: text.treeCaption,
          columns: [
            { id: "name", label: text.treeColumns.name },
            { id: "detail", label: text.treeColumns.detail },
            { id: "links", label: text.treeColumns.links },
          ],
          rows: [
            ...treeRows(nodes, formats(locale).list),
            ...(footer?.items ?? []).map((item) => ({
              id: `footer-${item.id}`,
              cells: {
                name: [item.keyLabel, item.title].filter(Boolean).join(" "),
                detail: [footer?.label, item.detail]
                  .filter(Boolean)
                  .join(" · "),
                links: "",
              },
            })),
          ],
        }
      : undefined;

  return (
    <Figure {...figure} table={table}>
      <div className={styles.map} data-variant={variant} data-levels={levels}>
        <div className={styles.treeFrame}>
          <InlineOverflow
            as="div"
            className={styles.treeScroll}
            centerOn={
              variant === "graph" ? `.${String(styles.root)}` : undefined
            }
          >
            <div className={styles.treeCanvas}>
              <div className={styles.root}>{root}</div>
              {nodes.length > 0 && (
                <ul
                  className={styles.tree}
                  data-empty={emptyTree || undefined}
                  role="list"
                >
                  {nodes.map((node) => (
                    <TreeNode key={node.id} node={node} text={text} />
                  ))}
                </ul>
              )}
            </div>
          </InlineOverflow>
        </div>
        {footer && footer.items.length > 0 && (
          <section className={styles.footer} aria-labelledby={footerId}>
            <p id={footerId}>{footer.label}</p>
            <ul role="list">
              {footer.items.map((item) => (
                <li key={item.id}>
                  {item.mark != null && (
                    <span aria-hidden="true">{item.mark}</span>
                  )}
                  <strong>
                    {[item.keyLabel, item.title].filter(Boolean).join(" ")}
                  </strong>
                  {item.detail && <small> · {item.detail}</small>}
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </Figure>
  );
}

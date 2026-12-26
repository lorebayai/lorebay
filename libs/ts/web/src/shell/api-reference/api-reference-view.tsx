"use client";

import { useTranslations } from "#translator";
import { matchesFoldedText } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { EmptyState } from "@lorebay/ui/empty-state";
import { Logo } from "@lorebay/ui/logo";
import { ManualCopyHint } from "@lorebay/ui/manual-copy";
import { SearchField } from "@lorebay/ui/search-field";
import { Skeleton } from "@lorebay/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@lorebay/ui/table";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Fragment, useMemo, useRef, useState } from "react";
import { AddressStateView } from "../not-found/address-state-view";
import { followRouteLink } from "../route-navigation";
import {
  sharedPathPrefix,
  type ApiAuth,
  type ApiReferenceField,
  type ApiReferenceGroup,
  type ApiReferenceMedia,
  type ApiReferenceOperation,
  type ApiReferenceParameter,
  type ApiReferenceType,
  type ApiReferenceTypeRef,
  type ApiReferenceVariant,
  type ApiReferenceViewProps,
} from "./api-reference-model";
import styles from "./api-reference-view.module.css";

function renderInlineCode(text: string) {
  return text.split(/(`[^`]+`)/gu).map((part, index) =>
    part.startsWith("`") && part.endsWith("`") && part.length > 2 ? (
      <code key={index} className={styles.inlineCode} dir="ltr">
        {part.slice(1, -1)}
      </code>
    ) : (
      part
    ),
  );
}

const problemTokenPattern = /(`[^`]+`|\b[a-z][a-z0-9_]*\.[a-z][a-z0-9_.]*\b)/gu;

function renderProblemText(text: string) {
  return text.split(problemTokenPattern).map((part, index) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length > 2) {
      return (
        <code key={index} className={styles.inlineCode} dir="ltr">
          {part.slice(1, -1)}
        </code>
      );
    }
    if (/^[a-z][a-z0-9_]*\.[a-z][a-z0-9_.]*$/u.test(part)) {
      return (
        <code key={index} className={styles.inlineCode} dir="ltr">
          {part}
        </code>
      );
    }
    return part;
  });
}

function renderTypeSummary(
  type: string,
  refs?: readonly ApiReferenceTypeRef[],
) {
  if (!refs?.length) return type;
  const escaped = refs
    .map(({ name }) => name.replace(/[.*+?^${}()|[\]\\]/gu, "\\$&"))
    .sort((a, b) => b.length - a.length);
  const byName = new Map(refs.map((ref) => [ref.name, ref]));
  const pattern = new RegExp(`\\b(${escaped.join("|")})\\b`, "gu");
  return type.split(pattern).map((part, index) => {
    const ref = byName.get(part);
    if (!ref) return part;
    return (
      <a
        key={`${ref.id}-${String(index)}`}
        href={`#${ref.id}`}
        className={styles.typeLink}
      >
        {ref.name}
      </a>
    );
  });
}

function renderWrappablePath(path: string) {
  const parts = path.split("/");
  return parts.map((part, index) => {
    if (index === 0 && part === "") return null;
    return (
      <Fragment key={index}>
        {index > 0 && parts[index - 1] !== "" && <wbr />}
        <span className={styles.pathSegment}>
          {index > 0 ? `/${part}` : part}
        </span>
      </Fragment>
    );
  });
}

function matchesQuery(
  operation: ApiReferenceOperation,
  query: string,
): boolean {
  const haystack = [
    operation.method,
    operation.path,
    operation.summary,
    operation.operationId ?? "",
    ...operation.problems.flatMap((problem) => [
      problem.status,
      ...problem.codes,
      problem.detail ?? "",
    ]),
  ].join(" ");
  return matchesFoldedText(haystack, query);
}

function authLabelKey(auth: ApiAuth) {
  if (auth === "none") return "web.shell.apiReference.authNone";
  if (auth === "optional") return "web.shell.apiReference.authOptional";
  return "web.shell.apiReference.authBearer";
}

function FieldsTable({
  fields,
  label,
}: {
  fields: readonly ApiReferenceField[];
  label: string;
}) {
  const t = useTranslations();
  if (!fields.length) return null;
  return (
    <>
      <div className={styles.desktopTable}>
        <Table variant="framed" aria-label={label}>
          <TableHeader>
            <TableRow>
              <TableHead>{t("web.shell.apiReference.columnName")}</TableHead>
              <TableHead>{t("web.shell.apiReference.columnType")}</TableHead>
              <TableHead>
                {t("web.shell.apiReference.columnDescription")}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {fields.map((field) => (
              <TableRow key={field.name}>
                <TableCell>
                  <code className={styles.mono} dir="ltr">
                    {field.name}
                  </code>
                  {field.required && (
                    <>
                      {" "}
                      <span className={styles.required}>
                        {t("web.shell.apiReference.required")}
                      </span>
                    </>
                  )}
                </TableCell>
                <TableCell>
                  <code className={styles.mono} dir="ltr">
                    {renderTypeSummary(field.type, field.typeRefs)}
                  </code>
                </TableCell>
                <TableCell lang="en" dir="ltr">
                  {field.description
                    ? renderInlineCode(field.description)
                    : "—"}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>
      <ul className={styles.phoneList}>
        {fields.map((field) => (
          <li key={field.name} className={styles.phoneRow}>
            <div className={styles.phoneMeta} dir="ltr">
              <code className={styles.mono}>{field.name}</code>
              <span>·</span>
              <code>{renderTypeSummary(field.type, field.typeRefs)}</code>
              {field.required && (
                <>
                  <span>·</span>
                  <span className={styles.required}>
                    {t("web.shell.apiReference.required")}
                  </span>
                </>
              )}
            </div>
            {field.description && (
              <p className={styles.phoneDescription} lang="en" dir="ltr">
                {renderInlineCode(field.description)}
              </p>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function VariantsList({
  variants,
}: {
  variants: readonly ApiReferenceVariant[];
}) {
  return (
    <ul className={styles.variantList}>
      {variants.map((variant, index) => (
        <li
          key={`${variant.name}-${String(index)}`}
          className={styles.variantCard}
        >
          <div className={styles.payloadMeta}>
            <h4 className={styles.variantName} lang="en" dir="ltr">
              {renderTypeSummary(variant.name, variant.typeRefs)}
            </h4>
            {variant.type !== variant.name && (
              <code className={styles.mono} dir="ltr">
                {renderTypeSummary(variant.type, variant.typeRefs)}
              </code>
            )}
          </div>
          {variant.description && (
            <p className={styles.description} lang="en" dir="ltr">
              {renderInlineCode(variant.description)}
            </p>
          )}
          <FieldsTable fields={variant.fields} label={variant.name} />
        </li>
      ))}
    </ul>
  );
}

function MediaBlock({
  media,
  label,
}: {
  media: ApiReferenceMedia;
  label: string;
}) {
  return (
    <div className={styles.subSection}>
      <div className={styles.payloadMeta}>
        <code className={styles.mono} dir="ltr">
          {media.contentType}
        </code>
        <code className={styles.mono} dir="ltr">
          {renderTypeSummary(media.schemaSummary, media.typeRefs)}
        </code>
      </div>
      <FieldsTable fields={media.fields} label={label} />
      {media.variants && <VariantsList variants={media.variants} />}
    </div>
  );
}

function ParametersBlock({
  parameters,
  label,
}: {
  parameters: readonly ApiReferenceParameter[];
  label: string;
}) {
  const t = useTranslations();
  return (
    <>
      <div className={styles.desktopTable}>
        <Table variant="framed" aria-label={label}>
          <TableHeader>
            <TableRow>
              <TableHead>{t("web.shell.apiReference.columnName")}</TableHead>
              <TableHead>
                {t("web.shell.apiReference.columnLocation")}
              </TableHead>
              <TableHead>{t("web.shell.apiReference.columnType")}</TableHead>
              <TableHead>
                {t("web.shell.apiReference.columnDescription")}
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {parameters.map((parameter) => (
              <TableRow key={`${parameter.location}:${parameter.name}`}>
                <TableCell>
                  <code className={styles.mono} dir="ltr">
                    {parameter.name}
                  </code>
                  {parameter.required && (
                    <>
                      {" "}
                      <span className={styles.required}>
                        {t("web.shell.apiReference.required")}
                      </span>
                    </>
                  )}
                </TableCell>
                <TableCell>
                  <code className={styles.mono} dir="ltr">
                    {parameter.location}
                  </code>
                </TableCell>
                <TableCell>
                  <code className={styles.mono} dir="ltr">
                    {renderTypeSummary(parameter.type, parameter.typeRefs)}
                  </code>
                </TableCell>
                <TableCell lang="en" dir="ltr">
                  {parameter.description
                    ? renderInlineCode(parameter.description)
                    : "—"}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </div>
      <ul className={styles.phoneList}>
        {parameters.map((parameter) => (
          <li
            key={`${parameter.location}:${parameter.name}`}
            className={styles.phoneRow}
          >
            <div className={styles.phoneMeta} dir="ltr">
              <code className={styles.mono}>{parameter.name}</code>
              <span>·</span>
              <code>{parameter.location}</code>
              <span>·</span>
              <code>
                {renderTypeSummary(parameter.type, parameter.typeRefs)}
              </code>
              {parameter.required && (
                <>
                  <span>·</span>
                  <span className={styles.required}>
                    {t("web.shell.apiReference.required")}
                  </span>
                </>
              )}
            </div>
            {parameter.description && (
              <p className={styles.phoneDescription} lang="en" dir="ltr">
                {renderInlineCode(parameter.description)}
              </p>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function OperationCard({
  operation,
  defaultOpen,
}: {
  operation: ApiReferenceOperation;
  defaultOpen?: boolean;
}) {
  const t = useTranslations();
  return (
    <li className={styles.operationCard} id={operation.id}>
      <Disclosure defaultOpen={defaultOpen}>
        <DisclosureTrigger variant="row" className={styles.operationTrigger}>
          <span className={styles.operationHead}>
            <span className={styles.operationLine}>
              <span
                className={styles.method}
                data-method={operation.method}
                dir="ltr"
              >
                {operation.method}
              </span>
              <code className={styles.path} dir="ltr">
                {operation.path}
              </code>
              <span className={styles.auth}>
                {t(authLabelKey(operation.auth))}
              </span>
            </span>
            <span className={styles.summary} lang="en" dir="ltr">
              {renderInlineCode(operation.summary)}
            </span>
          </span>
        </DisclosureTrigger>
        <DisclosurePanel className={styles.operationPanel}>
          {operation.operationId && (
            <div className={styles.metaRow}>
              <span>{t("web.shell.apiReference.operationId")}:</span>
              <code className={styles.mono} dir="ltr">
                {operation.operationId}
              </code>
            </div>
          )}
          {operation.description &&
            operation.description !== operation.summary && (
              <p className={styles.description} lang="en" dir="ltr">
                {renderInlineCode(operation.description)}
              </p>
            )}
          {operation.parameters.length > 0 && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.arguments")}
              </h3>
              <ParametersBlock
                parameters={operation.parameters}
                label={`${operation.method} ${operation.path} ${t("web.shell.apiReference.arguments")}`}
              />
            </section>
          )}
          {operation.requestBody && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.requestBody")}
                {operation.requestBody.required && (
                  <>
                    {" "}
                    <span className={styles.required}>
                      {t("web.shell.apiReference.required")}
                    </span>
                  </>
                )}
              </h3>
              {operation.requestBody.description && (
                <p className={styles.description} lang="en" dir="ltr">
                  {renderInlineCode(operation.requestBody.description)}
                </p>
              )}
              {operation.requestBody.media.map((media) => (
                <MediaBlock
                  key={media.contentType}
                  media={media}
                  label={`${operation.method} ${operation.path} ${t("web.shell.apiReference.requestBody")} ${media.contentType}`}
                />
              ))}
            </section>
          )}
          {operation.answers.length > 0 && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.answers")}
              </h3>
              {operation.answers.map((answer) => (
                <div key={answer.status} className={styles.subSection}>
                  <div className={styles.payloadMeta}>
                    <code className={styles.mono} dir="ltr">
                      {answer.status}
                    </code>
                    {answer.description && (
                      <span lang="en" dir="ltr">
                        {renderInlineCode(answer.description)}
                      </span>
                    )}
                  </div>
                  {answer.media.map((media) => (
                    <MediaBlock
                      key={media.contentType}
                      media={media}
                      label={`${operation.method} ${operation.path} ${answer.status} ${media.contentType}`}
                    />
                  ))}
                </div>
              ))}
            </section>
          )}
          {operation.problems.length > 0 && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.problems")}
              </h3>
              <ul className={styles.problemList}>
                {operation.problems.map((problem) => (
                  <li key={problem.status} className={styles.problemRow}>
                    <code className={styles.problemStatus} dir="ltr">
                      {problem.status}
                    </code>
                    <div className={styles.problemBody}>
                      {problem.detail ? (
                        <span
                          className={styles.problemText}
                          lang="en"
                          dir="ltr"
                        >
                          {renderProblemText(problem.detail)}
                        </span>
                      ) : (
                        problem.codes.length > 0 && (
                          <div className={styles.problemCodes}>
                            {problem.codes.map((code) => (
                              <code
                                key={code}
                                className={styles.problemCode}
                                dir="ltr"
                              >
                                {code}
                              </code>
                            ))}
                          </div>
                        )
                      )}
                    </div>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </DisclosurePanel>
      </Disclosure>
    </li>
  );
}

function TypeCard({ type }: { type: ApiReferenceType }) {
  return (
    <article id={type.id} className={styles.typeCard}>
      <div className={styles.typeHeader}>
        <h3 className={styles.typeName} lang="en" dir="ltr">
          {type.name}
        </h3>
        {type.type !== type.name && (
          <code className={styles.mono} dir="ltr">
            {type.type}
          </code>
        )}
      </div>
      {type.description && (
        <p className={styles.description} lang="en" dir="ltr">
          {renderInlineCode(type.description)}
        </p>
      )}
      <FieldsTable fields={type.fields} label={type.name} />
      {type.variants && <VariantsList variants={type.variants} />}
    </article>
  );
}

export function ApiReferenceView(props: ApiReferenceViewProps) {
  const t = useTranslations();
  const [query, setQuery] = useState("");
  const [copyFailed, setCopyFailed] = useState(false);
  const baseRef = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const phoneSearchRef = useRef<HTMLInputElement>(null);

  const groups: readonly ApiReferenceGroup[] = useMemo(() => {
    if (props.state !== "ready") return [];
    if (!query.trim()) return props.document.groups;
    return props.document.groups
      .map((group) => ({
        ...group,
        operations: group.operations.filter((op) => matchesQuery(op, query)),
      }))
      .filter((group) => group.operations.length > 0);
  }, [query, props]);

  const focusSearch = () => {
    const desktop = searchRef.current;
    const phone = phoneSearchRef.current;
    if (desktop && desktop.getClientRects().length > 0) {
      desktop.focus();
      return;
    }
    phone?.focus();
  };

  if (props.state === "error") {
    const errorProps =
      props.onRetry !== undefined
        ? { onRetry: props.onRetry }
        : { retryHref: props.retryHref ?? "" };
    return (
      <AddressStateView
        state="error"
        outside="standalone"
        title={t("web.shell.apiReference.errorTitle")}
        detail={props.detail ?? t("web.shell.apiReference.errorDetail")}
        {...errorProps}
      />
    );
  }

  const totalRoutes =
    props.state === "ready"
      ? props.document.groups.reduce(
          (sum, group) => sum + group.operations.length,
          0,
        )
      : 0;
  const types =
    props.state === "ready" && (!query.trim() || groups.length > 0)
      ? props.document.types
      : [];
  const firstOperationId = groups[0]?.operations[0]?.id;
  const version =
    props.state === "ready" ? `v${props.document.version}` : undefined;

  return (
    <div className={styles.page}>
      <header className={styles.header}>
        <div className={styles.headerInner}>
          <div className={styles.brandRow}>
            <Logo />
            {props.backHref && (
              <Button
                variant="secondary"
                size="sm"
                render={<a href={props.backHref} />}
                onClick={(event) => {
                  if (props.backHref) {
                    followRouteLink(event, props.backHref, props.onNavigate);
                  }
                }}
              >
                {t("web.shell.apiReference.back")}
              </Button>
            )}
          </div>
          <div className={styles.titleRow}>
            <h1 className={styles.title}>
              {t("web.shell.apiReference.title")}
            </h1>
            {props.state === "loading" ? (
              <Skeleton className={styles.loadingVersion} aria-hidden="true" />
            ) : (
              <code className={styles.version} lang="en" dir="ltr">
                {version}
              </code>
            )}
          </div>
          <div className={styles.baseRow}>
            <span className={styles.baseLabel}>
              {t("web.shell.apiReference.baseUrl")}
            </span>
            <code ref={baseRef} className={styles.baseCode} dir="ltr">
              {props.apiBase}
            </code>
            <CopyButton
              text={props.apiBase}
              label={t("web.shell.apiReference.copyBaseUrl")}
              size="sm"
              variant="secondary"
              selectionRef={baseRef}
              persistFailure
              onResult={(result) => {
                setCopyFailed(result === "failed");
              }}
            />
          </div>
          {copyFailed && <ManualCopyHint />}
        </div>
      </header>

      <div
        className={styles.body}
        aria-busy={props.state === "loading" || undefined}
      >
        <aside
          className={styles.sidebar}
          aria-label={t("web.shell.apiReference.indexLabel")}
        >
          {props.state === "ready" && totalRoutes > 0 && (
            <>
              <SearchField
                inputRef={searchRef}
                label={t("web.shell.apiReference.searchLabel")}
                placeholder={t("web.shell.apiReference.searchPlaceholder")}
                clearLabel={t("web.shell.apiReference.clearSearch")}
                value={query}
                onValueChange={setQuery}
              />
              {(groups.length > 0 || types.length > 0) && (
                <nav
                  className={styles.nav}
                  aria-label={t("web.shell.apiReference.routesLabel")}
                >
                  {groups.map((group) => {
                    const prefix = sharedPathPrefix(
                      group.operations.map((operation) => operation.path),
                    );
                    return (
                      <div key={group.id} className={styles.navGroup}>
                        <h2 className={styles.navHeading} lang="en" dir="ltr">
                          {group.label}
                        </h2>
                        {prefix && (
                          <p className={styles.navPrefix} dir="ltr">
                            {renderWrappablePath(prefix)}
                          </p>
                        )}
                        <ul className={styles.navList}>
                          {group.operations.map((operation) => {
                            const shownPath = prefix
                              ? operation.path.slice(prefix.length)
                              : operation.path;
                            return (
                              <li key={operation.id}>
                                <a
                                  className={styles.navLink}
                                  href={`#${operation.id}`}
                                  title={`${operation.method} ${operation.path}`}
                                >
                                  <span className={styles.navMethod} dir="ltr">
                                    {operation.method}
                                  </span>
                                  <span
                                    className={styles.navRoutePath}
                                    dir="ltr"
                                  >
                                    {prefix && (
                                      <VisuallyHidden>{prefix}</VisuallyHidden>
                                    )}
                                    {renderWrappablePath(shownPath)}
                                  </span>
                                </a>
                              </li>
                            );
                          })}
                        </ul>
                      </div>
                    );
                  })}
                  {types.length > 0 && (
                    <div className={styles.navGroup}>
                      <h2 className={styles.navHeading}>
                        {t("web.shell.apiReference.types")}
                      </h2>
                      <ul className={styles.navList}>
                        {types.map((type) => (
                          <li key={type.id}>
                            <a
                              className={styles.navLink}
                              href={`#${type.id}`}
                              title={type.name}
                            >
                              <span
                                className={styles.navPath}
                                lang="en"
                                dir="ltr"
                              >
                                {type.name}
                              </span>
                            </a>
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </nav>
              )}
            </>
          )}
        </aside>

        <main className={styles.main}>
          {props.state === "loading" ? (
            <div className={styles.loadingStack} role="status">
              <VisuallyHidden>
                {t("web.shell.apiReference.loading")}
              </VisuallyHidden>
              <Skeleton className={styles.loadingIntro} aria-hidden="true" />
              <Skeleton className={styles.loadingCard} aria-hidden="true" />
              <Skeleton className={styles.loadingCard} aria-hidden="true" />
              <Skeleton className={styles.loadingCard} aria-hidden="true" />
            </div>
          ) : (
            <>
              {totalRoutes > 0 && (
                <div className={styles.phoneSearch}>
                  <SearchField
                    inputRef={phoneSearchRef}
                    label={t("web.shell.apiReference.searchLabel")}
                    placeholder={t("web.shell.apiReference.searchPlaceholder")}
                    clearLabel={t("web.shell.apiReference.clearSearch")}
                    value={query}
                    onValueChange={setQuery}
                  />
                </div>
              )}

              {props.document.description && (
                <div className={styles.intro} lang="en" dir="ltr">
                  {props.document.description
                    .split(/\n{2,}/u)
                    .map((paragraph, index) => (
                      <p key={index}>{renderInlineCode(paragraph)}</p>
                    ))}
                </div>
              )}

              {totalRoutes === 0 ? (
                <EmptyState
                  reason="seal"
                  title={t("web.shell.apiReference.emptyTitle")}
                  description={t("web.shell.apiReference.emptyDetail")}
                />
              ) : groups.length === 0 ? (
                <EmptyState
                  reason="filtered"
                  title={t("web.shell.apiReference.noMatchesTitle")}
                  description={t("web.shell.apiReference.noMatchesDetail")}
                  action={
                    <Button
                      variant="secondary"
                      onClick={() => {
                        setQuery("");
                        focusSearch();
                      }}
                    >
                      {t("web.shell.apiReference.clearSearch")}
                    </Button>
                  }
                />
              ) : (
                groups.map((group) => (
                  <section
                    key={group.id}
                    className={styles.groupSection}
                    aria-labelledby={group.id}
                  >
                    <h2
                      id={group.id}
                      className={styles.groupHeading}
                      lang="en"
                      dir="ltr"
                    >
                      {group.label}
                    </h2>
                    <ul className={styles.operationList}>
                      {group.operations.map((operation) => (
                        <OperationCard
                          key={operation.id}
                          operation={operation}
                          defaultOpen={
                            !query.trim() && operation.id === firstOperationId
                          }
                        />
                      ))}
                    </ul>
                  </section>
                ))
              )}

              {types.length > 0 && (
                <section
                  id="types"
                  className={styles.groupSection}
                  aria-labelledby="types-heading"
                >
                  <h2 id="types-heading" className={styles.groupHeading}>
                    {t("web.shell.apiReference.types")}
                  </h2>
                  {types.map((type) => (
                    <TypeCard key={type.id} type={type} />
                  ))}
                </section>
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}

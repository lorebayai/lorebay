"use client";

import { useTranslations } from "#translator";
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
import { useMemo, useRef, useState } from "react";
import { AddressStateView } from "../not-found/address-state-view";
import { followRouteLink } from "../route-navigation";
import type {
  ApiReferenceField,
  ApiReferenceGroup,
  ApiReferenceOperation,
  ApiReferenceViewProps,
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
      problem.description ?? "",
    ]),
  ]
    .join(" ")
    .toLowerCase();
  return haystack.includes(query);
}

function FieldsTable({ fields }: { fields: readonly ApiReferenceField[] }) {
  const t = useTranslations();
  if (!fields.length) return null;
  return (
    <Table variant="framed">
      <TableHeader>
        <TableRow>
          <TableHead>{t("web.shell.apiReference.columnName")}</TableHead>
          <TableHead>{t("web.shell.apiReference.columnType")}</TableHead>
          <TableHead>{t("web.shell.apiReference.columnDescription")}</TableHead>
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
                {field.type}
              </code>
            </TableCell>
            <TableCell>{field.description ?? "—"}</TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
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
                {operation.auth === "none"
                  ? t("web.shell.apiReference.authNone")
                  : t("web.shell.apiReference.authBearer")}
              </span>
            </span>
            <span className={styles.summary}>{operation.summary}</span>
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
              <p className={styles.description}>{operation.description}</p>
            )}
          {operation.parameters.length > 0 && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.arguments")}
              </h3>
              <Table variant="framed">
                <TableHeader>
                  <TableRow>
                    <TableHead>
                      {t("web.shell.apiReference.columnName")}
                    </TableHead>
                    <TableHead>
                      {t("web.shell.apiReference.columnLocation")}
                    </TableHead>
                    <TableHead>
                      {t("web.shell.apiReference.columnType")}
                    </TableHead>
                    <TableHead>
                      {t("web.shell.apiReference.columnDescription")}
                    </TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {operation.parameters.map((parameter) => (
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
                          {parameter.type}
                        </code>
                      </TableCell>
                      <TableCell>{parameter.description ?? "—"}</TableCell>
                    </TableRow>
                  ))}
                </TableBody>
              </Table>
            </section>
          )}
          {operation.requestBody && (
            <section className={styles.subSection}>
              <h3 className={styles.subHeading}>
                {t("web.shell.apiReference.requestBody")}
              </h3>
              <div className={styles.payloadMeta}>
                <code className={styles.mono} dir="ltr">
                  {operation.requestBody.contentType}
                </code>
                <code className={styles.mono} dir="ltr">
                  {operation.requestBody.schemaSummary}
                </code>
                {operation.requestBody.required && (
                  <span className={styles.required}>
                    {t("web.shell.apiReference.required")}
                  </span>
                )}
              </div>
              <FieldsTable fields={operation.requestBody.fields} />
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
                    {answer.contentType && (
                      <code className={styles.mono} dir="ltr">
                        {answer.contentType}
                      </code>
                    )}
                    {answer.schemaSummary && (
                      <code className={styles.mono} dir="ltr">
                        {answer.schemaSummary}
                      </code>
                    )}
                    {answer.description && <span>{answer.description}</span>}
                  </div>
                  <FieldsTable fields={answer.fields} />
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
                    {problem.codes.length > 0 ? (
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
                    ) : (
                      <span className={styles.problemText}>
                        {problem.description ?? problem.status}
                      </span>
                    )}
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

export function ApiReferenceView(props: ApiReferenceViewProps) {
  const t = useTranslations();
  const [query, setQuery] = useState("");
  const [copyFailed, setCopyFailed] = useState(false);
  const baseRef = useRef<HTMLElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  const normalizedQuery = query.trim().toLowerCase();
  const groups: readonly ApiReferenceGroup[] = useMemo(() => {
    if (props.state !== "ready") return [];
    if (!normalizedQuery) return props.document.groups;
    return props.document.groups
      .map((group) => ({
        ...group,
        operations: group.operations.filter((op) =>
          matchesQuery(op, normalizedQuery),
        ),
      }))
      .filter((group) => group.operations.length > 0);
  }, [normalizedQuery, props]);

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
  const firstOperationId = groups[0]?.operations[0]?.id;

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
              <code className={styles.version} dir="ltr">
                {`v${props.document.version}`}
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
              {groups.length > 0 && (
                <nav
                  className={styles.nav}
                  aria-label={t("web.shell.apiReference.routesLabel")}
                >
                  {groups.map((group) => (
                    <div key={group.id} className={styles.navGroup}>
                      <h2 className={styles.navHeading}>{group.label}</h2>
                      <ul className={styles.navList}>
                        {group.operations.map((operation) => (
                          <li key={operation.id}>
                            <a
                              className={styles.navLink}
                              href={`#${operation.id}`}
                              title={`${operation.method} ${operation.path}`}
                            >
                              <span className={styles.navMethod} dir="ltr">
                                {operation.method}
                              </span>
                              <span className={styles.navPath} dir="ltr">
                                {operation.path}
                              </span>
                            </a>
                          </li>
                        ))}
                      </ul>
                    </div>
                  ))}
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
                    label={t("web.shell.apiReference.searchLabel")}
                    placeholder={t("web.shell.apiReference.searchPlaceholder")}
                    clearLabel={t("web.shell.apiReference.clearSearch")}
                    value={query}
                    onValueChange={setQuery}
                  />
                </div>
              )}

              {props.document.description && (
                <div className={styles.intro}>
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
                        searchRef.current?.focus();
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
                    <h2 id={group.id} className={styles.groupHeading}>
                      {group.label}
                    </h2>
                    <ul className={styles.operationList}>
                      {group.operations.map((operation) => (
                        <OperationCard
                          key={operation.id}
                          operation={operation}
                          defaultOpen={
                            !normalizedQuery &&
                            operation.id === firstOperationId
                          }
                        />
                      ))}
                    </ul>
                  </section>
                ))
              )}
            </>
          )}
        </main>
      </div>
    </div>
  );
}

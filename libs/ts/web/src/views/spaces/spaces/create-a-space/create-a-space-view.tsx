"use client";

import { useTranslations } from "#translator";
import { useContext } from "react";
import { filled } from "../../../../slots";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { routePath } from "../../../../routes";
import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import { slugFromName } from "@lorebay/ui/format";
import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { Link } from "@lorebay/ui/link";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import {
  Fragment,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
  type RefObject,
} from "react";
import {
  isValidSpaceSlug,
  suggestSpaceSlug,
  validateSpaceSlug,
} from "../../space-address";
import { spaceAddressMessages } from "../../space-words";
import { DirectoryDialog } from "../org-spaces/directory-dialog";
import css from "./create-a-space-view.module.css";

export interface SpaceDraft {
  name: string;
  slug: string;
  visibility: "Open" | "Private";
}

export interface CreateASpaceViewProps {
  lifecycle?: OverlayLifecycle;
  phone: boolean;
  navigation: RouteNavigation;
  namespace: string;
  webBase?: string;
  organization: string;
  personal?: boolean;
  showVisibility?: boolean;
  pending?: boolean;
  refusal?: {
    draft: SpaceDraft;
    field?: "name" | "slug";
    message: string;
    suggestion?: string;
  };
  takenSlugs: ReadonlySet<string>;
  initialName?: string;
  initialAddress?: string;
  privateLimit?: { line: string };
  limitLineEnd?: ReactNode;
  origin?: RefObject<HTMLElement | null>;
  onClose: () => void;
  onCreate: (draft: SpaceDraft) => void;
}

export function CreateASpaceView({
  lifecycle,
  phone,
  navigation,
  namespace,
  webBase,
  organization,
  personal,
  showVisibility = true,
  pending = false,
  refusal,
  takenSlugs,
  initialName = "",
  initialAddress,
  privateLimit,
  limitLineEnd,
  origin,
  onClose,
  onCreate,
}: CreateASpaceViewProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = webBase ?? inheritedBase;
  const form = useId();
  const addressInput = useRef<HTMLInputElement>(null);
  const [name, setName] = useState(initialName);
  const [edited, setEdited] = useState(initialAddress);
  const [visibility, setVisibility] =
    useState<SpaceDraft["visibility"]>("Open");
  const [attempted, setAttempted] = useState(initialAddress !== undefined);
  const fallbackSlug = takenSlugs.has("space")
    ? suggestSpaceSlug("space", takenSlugs)
    : "space";
  const needsManualSlug =
    Boolean(name.trim()) && slugFromName(name) === undefined;
  const slug =
    edited ?? (name.trim() ? (slugFromName(name) ?? fallbackSlug) : "");
  const validSlug = isValidSpaceSlug(slug);
  const nameError = name.trim() ? "" : t("web.spaces.createSpace.nameRequired");
  const addressError =
    validateSpaceSlug(
      slug,
      takenSlugs,
      spaceAddressMessages(t, organization),
    ) ?? "";
  const shownRefusal =
    refusal &&
    name.trim() === refusal.draft.name &&
    slug === refusal.draft.slug &&
    visibility === refusal.draft.visibility
      ? refusal
      : undefined;
  const isUnavailable =
    slug === "settings" || (validSlug && takenSlugs.has(slug));
  const showAddressError =
    attempted || (edited !== undefined && edited !== "") || isUnavailable;
  const nameMessage =
    (attempted && nameError) ||
    (shownRefusal?.field === "name" ? shownRefusal.message : "");
  const addressMessage =
    (showAddressError && addressError) ||
    (shownRefusal?.field === "slug" ? shownRefusal.message : "");
  const size = phone ? "touch" : "lg";
  const canCreate =
    allowedRouteHref(
      base,
      navigation,
      routePath("namespace", { namespace }),
      "namespace",
      { params: { namespace } },
    ) &&
    (!personal || isReleased("personal_spaces", navigation.released));
  const rawAddress = basedRouteHref(base, "space", {
    namespace,
    space: validSlug ? slug : "your-space",
  });
  const address = rawAddress?.replace(/^https?:\/\//u, "");
  const visibilityBlocked =
    showVisibility &&
    !personal &&
    visibility === "Private" &&
    Boolean(privateLimit);
  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (pending) return;
    setAttempted(true);
    if (
      !canCreate ||
      lifecycle?.open === false ||
      nameError ||
      addressError ||
      visibilityBlocked
    )
      return;
    onCreate({
      name: name.trim(),
      slug,
      visibility: showVisibility && !personal ? visibility : "Open",
    });
  }

  if (!canCreate || !address) return null;

  return (
    <DirectoryDialog
      lifecycle={lifecycle}
      phone={phone}
      size="question"
      hidePhoneClose
      equalActions
      onClose={onClose}
      origin={origin}
      title={t("web.spaces.createSpace.title")}
      footer={
        <>
          <Button
            size={size}
            type="submit"
            form={form}
            variant="primary"
            disabled={visibilityBlocked}
            loading={pending}
          >
            {t("web.spaces.createSpace.submit")}
          </Button>
          <Button size={size} onClick={onClose}>
            {t("web.spaces.createSpace.cancel")}
          </Button>
        </>
      }
    >
      <form
        className={css.form}
        data-phone={phone || undefined}
        id={form}
        onSubmit={submit}
        noValidate
      >
        <Field invalid={Boolean(nameMessage)}>
          <label className={css.nameLabel} htmlFor={form + "-name"}>
            {t("web.spaces.createSpace.nameLabel")}
          </label>
          <Input
            id={form + "-name"}
            dir="auto"
            value={name}
            aria-required="true"
            onValueChange={setName}
          />
          {nameMessage && <FieldError>{nameMessage}</FieldError>}
        </Field>
        {edited === undefined && !addressMessage && !needsManualSlug ? (
          <div className={css.address}>
            <p>
              {address.split(/(?<=\/)/u).map((part, index) => (
                <Fragment key={index}>
                  {part}
                  <wbr />
                </Fragment>
              ))}
            </p>
            <Link
              className={css.editAddress}
              variant="prose"
              render={<button type="button" />}
              onClick={() => {
                setEdited(slug);
              }}
            >
              {t("web.spaces.createSpace.editAddress")}
            </Link>
          </div>
        ) : (
          <Field invalid={Boolean(addressMessage)}>
            <FieldLabel className={css.label}>
              {t("web.spaces.createSpace.addressLabel")}
            </FieldLabel>
            <Input
              ref={addressInput}
              dir="ltr"
              value={slug}
              onValueChange={setEdited}
            />
            {needsManualSlug && !addressMessage && (
              <FieldDescription>
                {t("web.spaces.createSpace.nonLatinAddress")}
              </FieldDescription>
            )}
            {addressMessage && (
              <FieldError>
                {addressMessage
                  .split(/([a-z0-9]+(?:-[a-z0-9]+)+\.?)/gu)
                  .map((part, index) =>
                    index % 2 === 1 ? (
                      <span className={css.slugToken} key={index}>
                        {part}
                      </span>
                    ) : (
                      part
                    ),
                  )}
              </FieldError>
            )}
            {shownRefusal?.field === "slug" && shownRefusal.suggestion && (
              <Button
                size="page-action"
                variant="ghost"
                type="button"
                disabled={pending}
                onClick={() => {
                  setEdited(shownRefusal.suggestion);
                  addressInput.current?.focus();
                }}
              >
                {t.rich("web.spaces.address.trySuggestion", {
                  value: () => <bdi>{shownRefusal.suggestion}</bdi>,
                })}
              </Button>
            )}
          </Field>
        )}
        {showVisibility && !personal && (
          <div className={css.visibility}>
            <span className={css.label} id={form + "-visibility"}>
              {t("web.spaces.createSpace.visibilityLabel")}
            </span>
            <Select
              value={visibility}
              presentation={phone ? "sheet" : "popover"}
              onValueChange={(value) => {
                if (value === "Open" || (value === "Private" && !privateLimit))
                  setVisibility(value);
              }}
            >
              <SelectTrigger
                className={css.visibilityTrigger}
                aria-labelledby={form + "-visibility"}
              >
                <SelectValue>
                  {visibility === "Private"
                    ? t("web.spaces.createSpace.visibilityPrivate")
                    : t("web.spaces.createSpace.visibilityOpen")}
                </SelectValue>
              </SelectTrigger>
              <SelectContent
                size="lg"
                sheetTitle={t("web.spaces.createSpace.visibilityLabel")}
              >
                <SelectList>
                  <SelectItem value="Open">
                    {t("web.spaces.createSpace.visibilityOpen")}
                  </SelectItem>
                  <SelectItem value="Private" disabled={Boolean(privateLimit)}>
                    {t("web.spaces.createSpace.visibilityPrivate")}
                  </SelectItem>
                </SelectList>
              </SelectContent>
            </Select>
            {privateLimit && (
              <p role="status">
                {privateLimit.line}
                {filled(limitLineEnd) && " "}
                {limitLineEnd}
              </p>
            )}
          </div>
        )}
        {shownRefusal && !shownRefusal.field && (
          <OutcomeLine
            outcome={{ kind: "refused", message: shownRefusal.message }}
          />
        )}
      </form>
    </DirectoryDialog>
  );
}

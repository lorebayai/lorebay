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
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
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
  useState,
  type ReactNode,
  type SubmitEvent,
  type RefObject,
} from "react";
import { isValidSpaceSlug, validateSpaceSlug } from "../../space-address";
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
  const [name, setName] = useState(initialName);
  const [edited, setEdited] = useState(initialAddress);
  const [visibility, setVisibility] =
    useState<SpaceDraft["visibility"]>("Open");
  const [attempted, setAttempted] = useState(initialAddress !== undefined);
  const slug =
    edited ?? (name.trim() ? (slugFromName(name) ?? "space") : "");
  const validSlug = isValidSpaceSlug(slug);
  const nameError = name.trim() ? "" : "Enter a space name.";
  const addressError =
    validateSpaceSlug(slug, takenSlugs, {
      reserved: t("web.spaces.address.reserved", { organization }),
      invalid: t("web.spaces.address.invalid"),
      taken: (suggestion) =>
        t("web.spaces.address.taken", { organization, suggestion }),
    }) ?? "";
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
      onClose={onClose}
      origin={origin}
      title="Create a space"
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
            Create space
          </Button>
          <Button size={size} onClick={onClose}>
            Cancel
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
            Name
          </label>
          <Input
            id={form + "-name"}
            value={name}
            aria-required="true"
            onValueChange={setName}
          />
          {nameMessage && <FieldError>{nameMessage}</FieldError>}
        </Field>
        {edited === undefined && !addressMessage ? (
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
              Edit address
            </Link>
          </div>
        ) : (
          <Field invalid={Boolean(addressMessage)}>
            <FieldLabel className={css.label}>Address</FieldLabel>
            <Input value={slug} onValueChange={setEdited} />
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
              Who can find it?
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
                <SelectValue />
              </SelectTrigger>
              <SelectContent size="lg" sheetTitle="Who can find it?">
                <SelectList>
                  <SelectItem value="Open">Open</SelectItem>
                  <SelectItem value="Private" disabled={Boolean(privateLimit)}>
                    Private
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

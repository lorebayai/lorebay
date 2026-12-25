"use client";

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
import { isValidSpaceSlug, spaceSlugMaxLength } from "../../space-address";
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
  refusal?: { draft: SpaceDraft; field?: "name" | "slug"; message: string };
  addressUnavailable: (slug: string) => "reserved" | "taken" | undefined;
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
  addressUnavailable,
  initialName = "",
  initialAddress,
  privateLimit,
  limitLineEnd,
  origin,
  onClose,
  onCreate,
}: CreateASpaceViewProps) {
  const inheritedBase = useContext(FrameWebBase);
  const base = webBase ?? inheritedBase;
  const form = useId();
  const [name, setName] = useState(initialName);
  const [edited, setEdited] = useState(initialAddress);
  const [visibility, setVisibility] =
    useState<SpaceDraft["visibility"]>("Open");
  const [attempted, setAttempted] = useState(initialAddress !== undefined);
  const slug =
    edited ??
    name
      .trim()
      .toLowerCase()
      .normalize("NFKD")
      .replace(/\p{Mark}/gu, "")
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-|-$/g, "")
      .slice(0, spaceSlugMaxLength)
      .replace(/-+$/u, "");
  const validSlug = isValidSpaceSlug(slug);
  const availability = validSlug ? addressUnavailable(slug) : undefined;
  const nameError = name.trim() ? "" : "Enter a space name.";
  const addressError =
    availability === "reserved"
      ? `${slug} is reserved for settings. Choose another.`
      : availability === "taken"
        ? `${slug} is already taken in ${organization}. Try ${slug}-2.`
        : validSlug
          ? ""
          : "Use 1 to 63 lowercase letters (a–z), numbers or hyphens, starting and ending with a letter or number.";
  const shownRefusal =
    refusal &&
    name.trim() === refusal.draft.name &&
    slug === refusal.draft.slug &&
    visibility === refusal.draft.visibility
      ? refusal
      : undefined;
  const showAddressError =
    attempted ||
    (edited !== undefined && edited !== "") ||
    availability !== undefined;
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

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
      .replace(/^-|-$/g, "");
  const validSlug = /^[a-z0-9]+(?:-[a-z0-9]+)*$/u.test(slug);
  const availability = validSlug ? addressUnavailable(slug) : undefined;
  const nameError = name.trim() ? "" : "Enter a space name.";
  const addressError =
    availability === "reserved"
      ? `That address is used by ${organization}.`
      : availability === "taken"
        ? `Taken in ${organization}. Try ${slug}-2.`
        : validSlug
          ? ""
          : "Enter an address with lowercase letters, numbers and hyphens.";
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
  const address = basedRouteHref(base, "space", {
    namespace,
    space: validSlug ? slug : "your-space",
  });
  const visibilityBlocked =
    !personal && visibility === "Private" && Boolean(privateLimit);
  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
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
      visibility: personal ? "Open" : visibility,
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
        <Field invalid={attempted && Boolean(nameError)}>
          <label className={css.nameLabel} htmlFor={form + "-name"}>
            Name
          </label>
          <Input
            id={form + "-name"}
            value={name}
            aria-required="true"
            onValueChange={setName}
          />
          {attempted && nameError && <FieldError>{nameError}</FieldError>}
        </Field>
        {edited === undefined && !(attempted && addressError) ? (
          <div className={css.address}>
            <p>
              {address.split(/(?<=[/-])/u).map((part, index) => (
                <Fragment key={index}>
                  {part}
                  <wbr />
                </Fragment>
              ))}
            </p>
            <Button
              size={size}
              variant="ghost"
              onClick={() => {
                setEdited(slug);
              }}
            >
              Edit address
            </Button>
          </div>
        ) : (
          <Field>
            <FieldLabel className={css.label}>Address</FieldLabel>
            <Input
              value={slug}
              onValueChange={setEdited}
              aria-describedby={
                attempted && addressError ? form + "-address-error" : undefined
              }
            />
          </Field>
        )}
        {!personal && (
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
              <SelectTrigger aria-labelledby={form + "-visibility"}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent sheetTitle="Who can find it?">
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
        {attempted && addressError && (
          <p
            role="status"
            id={form + "-address-error"}
            className={css.addressError}
          >
            {addressError}
          </p>
        )}
      </form>
    </DirectoryDialog>
  );
}

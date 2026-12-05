import { useLayoutEffect, useRef, useState, type RefObject } from "react";

type Form = "kanban" | "shelves";
type Place = { form: Form; key?: string; focus: boolean };
const taskButton = "[data-task-anchor]";

export function taskAnchor(form: HTMLElement | null, key: string) {
  return form?.querySelector<HTMLElement>(
    `${taskButton}[data-task-anchor="${CSS.escape(key)}"]`,
  );
}

function taskInView(form: HTMLElement | null) {
  if (!form) return undefined;
  const area = form.getBoundingClientRect();
  const sheet = form.closest("main")?.getBoundingClientRect();
  const strip = form
    .querySelector("[data-kanban-scroll]")
    ?.getBoundingClientRect();
  return Array.from(form.querySelectorAll<HTMLElement>(taskButton)).find(
    (card) => {
      const box = card.getBoundingClientRect();
      const lane = card
        .closest("[data-kanban-column]")
        ?.getBoundingClientRect();
      const left = Math.max(0, area.left, strip?.left ?? 0);
      const right = Math.min(
        innerWidth,
        area.right,
        strip?.right ?? innerWidth,
      );
      const top = Math.max(0, area.top, sheet?.top ?? 0, lane?.top ?? 0);
      const bottom = Math.min(
        innerHeight,
        area.bottom,
        sheet?.bottom ?? innerHeight,
        lane?.bottom ?? innerHeight,
      );
      return (
        box.width > 0 &&
        box.height > 0 &&
        Math.min(box.bottom, bottom) - Math.max(box.top, top) >=
          Math.min(36, box.height) &&
        Math.min(box.right, right) - Math.max(box.left, left) >= box.width / 2
      );
    },
  )?.dataset.taskAnchor;
}

export function useBoardPlace(
  available: boolean,
  phone: boolean,
  record: string | undefined,
  returnFocus: RefObject<HTMLElement | null>,
) {
  const kanban = useRef<HTMLDivElement>(null);
  const shelves = useRef<HTMLDivElement>(null);
  const layout = useRef<HTMLDivElement>(null);
  const shelfScroll = useRef(0);
  const openRecord = useRef(record);
  const recordOrigin = useRef<Form | undefined>(undefined);
  const [place, setPlace] = useState<Place>();

  useLayoutEffect(() => {
    if (record && (record !== openRecord.current || !recordOrigin.current))
      recordOrigin.current = place?.form;
    openRecord.current = record;
  }, [place?.form, record]);

  useLayoutEffect(() => {
    const host = layout.current;
    const sheet = host?.parentElement;
    if (!available || phone || !host || !sheet) return;
    const main = host.closest("main");
    const pane = record
      ? host.querySelector<HTMLElement>("aside[data-record-pinned]")
      : null;
    let revealFrame = 0;
    const measure = () => {
      const top =
        host.getBoundingClientRect().top +
        window.scrollY +
        (main?.scrollTop ?? 0);
      host.style.setProperty("--tasks-board-top", `${String(top)}px`);
      if (!pane) return;
      cancelAnimationFrame(revealFrame);
      revealFrame = requestAnimationFrame(() => {
        const bottom = Math.min(
          window.innerHeight,
          main?.getBoundingClientRect().bottom ?? window.innerHeight,
        );
        if (pane.getBoundingClientRect().bottom > bottom + 1) {
          pane.scrollIntoView({
            block: "end",
            inline: "nearest",
            behavior: "instant",
          });
        }
      });
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(sheet);
    observer.observe(host);
    window.addEventListener("resize", measure);
    return () => {
      cancelAnimationFrame(revealFrame);
      observer.disconnect();
      window.removeEventListener("resize", measure);
    };
  }, [available, phone, record]);

  useLayoutEffect(() => {
    const shelf = shelves.current;
    if (!available || phone || !shelf) return;
    const save = () => {
      if (!openRecord.current && shelf.getClientRects().length) {
        shelfScroll.current = shelf.scrollTop;
      }
    };
    shelf.addEventListener("scroll", save, { passive: true });
    return () => {
      shelf.removeEventListener("scroll", save);
    };
  }, [available, phone]);

  useLayoutEffect(() => {
    const shelf = shelves.current;
    if (!available || phone || !shelf || place?.form !== "shelves") return;
    const carryOnClose = !record && recordOrigin.current === "kanban";
    if (!record && !carryOnClose) {
      shelf.scrollTop = shelfScroll.current;
      return;
    }
    const taskKey = record ?? place.key;
    const card = taskKey && taskAnchor(shelf, taskKey);
    if (card) {
      const pane = shelf.getBoundingClientRect();
      const bounds = card.getBoundingClientRect();
      if (bounds.top < pane.top || bounds.bottom > pane.bottom) {
        shelf.scrollTop += bounds.top - pane.top - 16;
      }
    }
  }, [available, phone, place, record]);

  useLayoutEffect(() => {
    const forms = { kanban: kanban.current, shelves: shelves.current };
    if (!available || !forms.kanban || !forms.shelves) return;
    const showing = (): Form =>
      forms.kanban?.getClientRects().length ? "kanban" : "shelves";
    let active = showing();
    let seen = taskInView(forms[active]);
    let focused: string | undefined;
    const readPlace = () => {
      if (active === showing()) seen = taskInView(forms[active]) ?? seen;
    };
    const onFocus = (event: FocusEvent) => {
      const target = event.target;
      focused =
        target instanceof HTMLElement && forms[active]?.contains(target)
          ? target.closest<HTMLElement>(taskButton)?.dataset.taskAnchor
          : undefined;
    };
    setPlace({ form: active, focus: false });
    const observer = new ResizeObserver(() => {
      const next = showing();
      if (active === next) {
        readPlace();
        return;
      }
      const key = openRecord.current ?? focused ?? seen;
      active = next;
      seen = key;
      setPlace({ form: next, key, focus: !!focused && !openRecord.current });
    });
    observer.observe(forms.kanban);
    observer.observe(forms.shelves);
    document.addEventListener("scroll", readPlace, true);
    document.addEventListener("focusin", onFocus);
    return () => {
      observer.disconnect();
      document.removeEventListener("scroll", readPlace, true);
      document.removeEventListener("focusin", onFocus);
    };
  }, [available]);

  useLayoutEffect(() => {
    if (!available || !place?.key) return;
    const form = place.form === "kanban" ? kanban.current : shelves.current;
    const key = place.key;
    const frame = requestAnimationFrame(() => {
      const card = taskAnchor(form, key);
      if (card?.getClientRects().length) {
        if (place.form === "shelves" && !openRecord.current) {
          card.scrollIntoView({ block: "nearest", inline: "nearest" });
        }
        if (place.focus && !openRecord.current)
          card.focus({ preventScroll: true });
      }
      if (openRecord.current) {
        const trigger = taskAnchor(form, openRecord.current);
        if (trigger?.getClientRects().length) returnFocus.current = trigger;
      }
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [available, place, returnFocus]);

  useLayoutEffect(() => {
    if (record || !recordOrigin.current) return;
    const previousForm = recordOrigin.current;
    recordOrigin.current = undefined;
    if (previousForm !== "shelves" || place?.form !== "kanban" || !place.key)
      return;
    const card = taskAnchor(kanban.current, place.key);
    const frame = requestAnimationFrame(() => {
      card?.scrollIntoView({ block: "nearest", inline: "nearest" });
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [place, record]);

  return { kanban, shelves, layout, place };
}

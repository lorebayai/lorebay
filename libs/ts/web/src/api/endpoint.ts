import type { z } from "zod";

/** A Web API operation where {name} fills one segment and {name+} fills slash-separated segments. */
export interface Endpoint<In extends z.ZodType, Out extends z.ZodType> {
  readonly method: "GET" | "POST" | "PATCH" | "DELETE";
  readonly path: string;
  readonly input: In;
  readonly answer: Out;
  readonly surface: string;
  readonly caller: "web_session" | "signed_out" | "none";
  /** The media type a streamed read asks for; any, when absent. */
  readonly accept?: string;
  /** Sends a POST or DELETE input as query parameters; otherwise sends a JSON body. */
  readonly queryInput?: true;
  /** Fixed query parameters sent alongside the input. */
  readonly query?: Readonly<Record<string, string>>;
  /** Omits the idempotency key for an operation whose server does not accept one. */
  readonly noIdempotencyKey?: true;
}

type WithMethod<
  In extends z.ZodType,
  Out extends z.ZodType,
  Method extends Endpoint<In, Out>["method"],
> = Endpoint<In, Out> & { readonly method: Method };

/** Defines an operation while preserving its method for the caller's options. */
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: WithMethod<In, Out, "GET">,
): WithMethod<In, Out, "GET">;
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: WithMethod<In, Out, "POST"> & { readonly noIdempotencyKey: true },
): WithMethod<In, Out, "POST"> & { readonly noIdempotencyKey: true };
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: WithMethod<In, Out, "POST">,
): WithMethod<In, Out, "POST">;
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: WithMethod<In, Out, "PATCH">,
): WithMethod<In, Out, "PATCH">;
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: WithMethod<In, Out, "DELETE">,
): WithMethod<In, Out, "DELETE">;
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: Endpoint<In, Out>,
): Endpoint<In, Out>;
export function endpoint<In extends z.ZodType, Out extends z.ZodType>(
  spec: Endpoint<In, Out>,
): Endpoint<In, Out> {
  return spec;
}

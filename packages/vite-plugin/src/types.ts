// The optional marker identifies composition props to the cascade planner without
// requiring callers to attach metadata to ordinary clsx inputs.
export type ClassName =
  | null
  | undefined
  | ((string | number | boolean | readonly ClassName[] | Readonly<Record<string, any>>)
    & { readonly __xcssClassName__?: true })

export type { XState } from "./xstate.js"

/** Variant labels are checked against the connected XCSS module. */
export type XVariant = string | false | null | undefined | readonly (string | false | null | undefined)[]

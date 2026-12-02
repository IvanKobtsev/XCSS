declare module "*.xcss" {
  export const styles: Record<string, string & { readonly __xcssClassName__: true }>;
  export const cssVars: Readonly<Record<string, string>>;

  export type Variants<Group extends string> =
    string & { readonly __xcssVariantGroup__?: Group };

}

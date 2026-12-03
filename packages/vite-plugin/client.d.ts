declare module "*.xcss" {
  const styles: Record<string, string & { readonly __xcssClassName__: true }>;
  export default styles;

  export type Variants<Group extends string> =
    string & { readonly __xcssVariantGroup__?: Group };

}

use std::sync::Arc;
use xcss_analysis::AnalysisHost;
use xcss_source::{FileId, SourceFile};
use xcss_typescript::{Project, class_usage};

fn plan(source: &str) -> xcss_typescript::ClassUsagePlan {
    plan_files(&[("app.tsx", source)])
}

fn plan_files(sources: &[(&str, &str)]) -> xcss_typescript::ClassUsagePlan {
    let mut host = AnalysisHost::new();
    for name in ["button", "submit", "form", "other", "shared"] {
        host.set_file(FileId(format!("{name}.xcss")), 1, ".root { color: red; }")
            .unwrap();
    }
    let prelude = r#"
import { b } from './button-styles';
import { s } from './submit-styles';
import { f } from './form-styles';
import { o } from './other-styles';
import { shared } from './shared-styles';
type ClassName = null | undefined | ((string | number | boolean | readonly ClassName[] | Readonly<Record<string, any>>) & { readonly __xcssClassName__?: true });
declare global { namespace JSX { interface IntrinsicElements { div: any } } }
declare function hook(value: unknown): void;
"#;
    let mut project = Project {
        config: "tsconfig.json".into(),
        files: std::iter::once(("tsconfig.json", serde_json::json!({
            "compilerOptions": { "strict": true, "jsx": "preserve", "module": "esnext", "moduleResolution": "bundler" },
            "files": sources.iter().map(|(path, _)| *path).collect::<Vec<_>>()
        }).to_string()))
            .chain(sources.iter().map(|(path, source)| (*path, format!("{prelude}\n{source}"))))
            .map(|(path, text)| {
                let id = FileId(path.into()); (id.clone(), Arc::new(SourceFile::new(id, 1, text)))
            }).collect(),
    };
    for (binding, name) in [
        ("b", "button"),
        ("s", "submit"),
        ("f", "form"),
        ("o", "other"),
        ("shared", "shared"),
    ] {
        let id = FileId(format!("{name}-styles.ts"));
        project.files.insert(
            id.clone(),
            Arc::new(SourceFile::new(
                id,
                1,
                format!("import styles from './{name}.xcss'; export const {binding} = styles;"),
            )),
        );
    }
    class_usage(&project, &host.snapshot()).unwrap()
}
fn level(plan: &xcss_typescript::ClassUsagePlan, name: &str) -> u32 {
    plan.cascade_levels[&FileId(format!("{name}.xcss"))]
}

#[test]
fn chain_branch_and_hook_uses() {
    let p = plan(
        r#"
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]} />; }
function Submit(props: { className?: ClassName }) { return <Button className={s.root} />; }
function Form() { hook(f.root); return <div><Button className={f.root}/><Submit className={f.root}/></div>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(
        (level(&p, "button"), level(&p, "submit"), level(&p, "form")),
        (0, 1, 2)
    );
}

#[test]
fn composed_class_props_track_nested_arrays_aliases_and_forwarding() {
    let p = plan(
        r#"
type Classes = ClassName;
declare const active: boolean;
function Button(props: { class?: Classes }) { return <div xClass={[b.root, props.class]}/>; }
function SubmitButton(props: { class?: Classes }) { return <Button class={[s.root, [props.class, active && 'global'], null]}/>; }
function Wrapper(props: { class?: Classes }) { return <SubmitButton {...props}/>; }
function Form() { const classes: Classes = [[f.root], false, undefined, 1, { global: active }]; return <Wrapper {...{ class: classes }}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(
        (level(&p, "button"), level(&p, "submit"), level(&p, "form")),
        (0, 1, 2)
    );
}

#[test]
fn unmarked_composition_and_untyped_props_do_not_rank() {
    let p = plan(
        r#"
type Unmarked = string | number | boolean | null | undefined | readonly Unmarked[] | Readonly<Record<string, any>>;
function Text(props: { class?: string }) { return <div xClass={b.root}/>; }
function Composition(props: { class?: Unmarked }) { return <div xClass={s.root}/>; }
function Any(props: { class?: any }) { return <div xClass={o.root}/>; }
function Unknown(props: { class?: unknown }) { return <div xClass={shared.root}/>; }
function Form() { return <div><Text class={f.root}/><Composition class={[f.root]}/><Any class={f.root}/><Unknown class={f.root}/></div>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(level(&p, "form"), 0);
}
#[test]
fn forwarding_is_per_prop_and_does_not_increment() {
    let p = plan(
        r#"
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]} />; }
function Submit(props: { className?: ClassName }) { return <Button className={s.root} />; }
function Wrapper({ low, high }: { low?: ClassName; high?: ClassName }) { return <div><Button className={low}/><Submit className={high}/></div>; }
function Form() { return <Wrapper low={f.root}/>; }
function Other() { return <Wrapper high={o.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "form"), level(&p, "other")), (1, 2));
}
#[test]
fn cross_file_shared_modules_are_boundaries_and_string_passes_do_not_rank() {
    let p = plan_files(&[
        (
            "app.tsx",
            r#"
import { B } from './other';
export function A(props: { className?: ClassName }) { hook(shared.root); return <B className={shared.root}/>; }
function Local() { return <div xClass={shared.root}/>; }
function Text(props: { className?: string }) { return <div/>; }
function Form() { return <Text className={f.root}/>; }
"#,
        ),
        (
            "other.tsx",
            r#"
import { A } from './app';
export function B(props: { className?: ClassName }) { hook(shared.root); return <A className={shared.root}/>; }
"#,
        ),
    ]);
    assert_eq!(
        p.diagnostics.iter().filter(|d| d.code == "XC-514").count(),
        1,
        "{:?}",
        p.diagnostics
    );
    assert!(!p.diagnostics.iter().any(|d| d.code == "XC-010"));
    let warning = p.diagnostics.iter().find(|d| d.code == "XC-514").unwrap();
    assert!(
        warning
            .message
            .to_string()
            .contains("multiple source files")
    );
    assert_eq!(warning.related.len(), 3);
    assert_eq!((level(&p, "shared"), level(&p, "form")), (0, 0));
}

#[test]
fn same_file_components_share_one_default_import_at_level_zero() {
    let p = plan(
        r#"
import styles from './shared.xcss';
function A() { return <div xClass={styles.root}/>; }
function B() { return <div xClass={styles.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(level(&p, "shared"), 0);
}

#[test]
fn same_file_shared_module_uses_maximum_level_in_either_declaration_order() {
    let low = "function Low(props: { className?: ClassName }) { return <div xClass={[styles.root, props.className]}/>; }";
    let high = "function High(props: { className?: ClassName }) { return <Low className={styles.root}/>; }";
    for declarations in [format!("{low}\n{high}"), format!("{high}\n{low}")] {
        let p = plan(&format!(
            r#"
import styles from './shared.xcss';
{declarations}
function Form() {{ return <High className={{f.root}}/>; }}
function Other() {{ return <Low className={{o.root}}/>; }}
"#
        ));
        assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
        assert_eq!(
            (level(&p, "shared"), level(&p, "form"), level(&p, "other")),
            (1, 2, 1)
        );
    }
}

#[test]
fn same_file_shared_module_positive_cycles_are_reported() {
    let p = plan(
        r#"
import styles from './shared.xcss';
function A(props: { className?: ClassName }) { return <B className={styles.root}/>; }
function B(props: { className?: ClassName }) { return <A className={styles.root}/>; }
"#,
    );
    assert_eq!(p.diagnostics.len(), 1, "{:?}", p.diagnostics);
    assert_eq!(p.diagnostics[0].code, "XC-010");
    assert_eq!(level(&p, "shared"), 0);
}

#[test]
fn same_file_shared_module_forwarding_cycles_do_not_raise_levels() {
    let p = plan(
        r#"
import styles from './shared.xcss';
function A(props: { className?: ClassName }) { return <div xClass={styles.root}><B className={props.className}/></div>; }
function B(props: { className?: ClassName }) { return <div xClass={styles.root}><A className={props.className}/></div>; }
function Form() { return <A className={f.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "shared"), level(&p, "form")), (0, 1));
}
#[test]
fn positive_cycles_fail_but_forwarding_cycles_do_not() {
    let p = plan(
        r#"
function A(props: { className?: ClassName }) { return <B className={b.root}/>; }
function B(props: { className?: ClassName }) { return <A className={s.root}/>; }
"#,
    );
    assert_eq!(
        p.diagnostics.iter().filter(|d| d.code == "XC-010").count(),
        2,
        "{:?}",
        p.diagnostics
    );
    let p = plan(
        r#"
function A(props: { className?: ClassName }) { return <B className={props.className}/>; }
function B(props: { className?: ClassName }) { return <A className={props.className}/>; }
function Form() { return <A className={f.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(level(&p, "form"), 1);
}
#[test]
fn opaque_targets_and_all_private_modules() {
    let p = plan(
        r#"
declare function External(props: { className?: ClassName }): any;
function Form() { hook(o.root); return <External className={f.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "form"), level(&p, "other")), (1, 1));
}

#[test]
fn spreads_forward_each_effective_prop() {
    let p = plan(
        r#"
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]}/>; }
function Submit(props: { className?: ClassName }) { return <Button className={s.root}/>; }
function Wrapper(props: { className?: ClassName }) { return <Submit {...props}/>; }
function Form() { const className = f.root; const props = { className }; return <Wrapper {...props}/>; }
function Other() { return <Submit className={o.root} {...{ className: undefined }}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "form"), level(&p, "other")), (2, 0));
}

#[test]
fn precise_prop_types_and_type_only_references_are_not_consumption() {
    let p = plan(
        r#"
const classAlias: ClassName = f.root;
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]}/>; }
function Wrapper(props: { className?: typeof f.root }) { type Example = typeof b.root; return <Button className={props.className}/>; }
function Form() { return <Wrapper className={classAlias}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "button"), level(&p, "form")), (0, 1));
}

#[test]
fn optional_union_spreads_preserve_possible_values() {
    let p = plan(
        r#"
declare const condition: boolean;
function Button(props: { className?: ClassName }) { return <div xClass={[b.root, props.className]}/>; }
function Submit(props: { className?: ClassName }) { return <Button className={s.root}/>; }
function Form() { const props = condition ? { className: f.root } : {}; return <Submit {...props}/>; }
function Other() { const props = condition ? { className: undefined } : {}; return <Submit className={o.root} {...props}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!((level(&p, "form"), level(&p, "other")), (2, 2));
}

#[test]
fn render_callbacks_belong_to_the_enclosing_component() {
    let p = plan(
        r#"
function Button(props: { className?: ClassName }) { return <div xClass={b.root}/>; }
function Form() { return <div xClass={f.root}>{[1, 2].map(n => <Button className={f.root}/>)}</div>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(level(&p, "form"), 1);
}

#[test]
fn class_render_methods_and_wrappers_are_resolved() {
    let p = plan(
        r#"
declare class Base<P> { props: P; constructor(props: P); }
class Button extends Base<{ className?: ClassName }> { render() { return <div xClass={[b.root, this.props.className]}/>; } }
class Submit extends Base<{ className?: ClassName }> { render() { return <Button className={s.root}/>; } }
class Wrapper extends Base<{ className?: ClassName }> { render() { return <Submit className={this.props.className}/>; } }
function Form() { return <Wrapper className={f.root}/>; }
"#,
    );
    assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
    assert_eq!(
        (level(&p, "button"), level(&p, "submit"), level(&p, "form")),
        (0, 1, 2)
    );
}

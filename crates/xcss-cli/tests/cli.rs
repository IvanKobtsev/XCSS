use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
};
static SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[test]
fn naming_conventions_apply_to_check_and_compile() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), "@export $header-height = 2px; .ButtonRoot { $:is-selected { color: red; } } @variants button-kind: .ButtonRoot;").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let initial = run(&["check"]);
    assert!(!initial.status.success());
    assert!(String::from_utf8_lossy(&initial.stderr).contains("XC-221"));
    fs::write(root.join("xcss.config.json"), r#"{"namingConventions":{"constants":"kebab-case","states":"kebab-case","variantGroups":"kebab-case"}}"#).unwrap();
    for args in [vec!["check"], vec!["compile", "a.xcss", "-o", "out.css"]] {
        let output = run(&args);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    fs::write(
        root.join("xcss.config.json"),
        r#"{"namingConventions":{"classes":"invalid"}}"#,
    )
    .unwrap();
    let invalid = run(&["check"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("namingConventions.classes"));
}

#[test]
fn custom_states_are_checked_against_connected_jsx() {
    let root = sandbox();
    fs::write(
        root.join("a.xcss"),
        ".Button { $:phase--draft { color: red; } }",
    )
    .unwrap();
    fs::write(root.join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}"#).unwrap();
    let source = "import styles from './a.xcss'; declare global { namespace JSX { interface IntrinsicElements { div: any } } } <div xState={{ phase: 'draft' }} />;";
    fs::write(root.join("app.tsx"), source).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .arg("check")
            .output()
            .unwrap()
    };
    let good = run();
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    fs::write(
        root.join("app.tsx"),
        source.replace("'draft'", "'published'"),
    )
    .unwrap();
    let bad = run();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("XC-016"));
}

#[test]
fn imported_variants_warn_without_failing_and_placeholders_are_explicit() {
    let root = sandbox();
    fs::write(
        root.join("a.xcss"),
        "@variants Status from './dto.ts' as State; .selected { @not-implemented; }",
    )
    .unwrap();
    fs::write(
        root.join("dto.ts"),
        "export type Status = 'selected' | 'inactive';",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    for args in [vec!["check"], vec!["compile", "a.xcss", "-o", "out.css"]] {
        let output = run(&args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        assert!(stderr.contains("XC-518"), "{stderr}");
        assert!(
            !stderr.contains("XC-503") && !stderr.contains("XC-515"),
            "{stderr}"
        );
    }
    fs::write(root.join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"module":"esnext","moduleResolution":"bundler","paths":{"@/*":["./*"]}},"files":["app.ts"]}"#).unwrap();
    fs::write(
        root.join("app.ts"),
        "import styles, { type Variants } from './a.xcss'; const status: Variants<'State'> = 'wrong';",
    )
    .unwrap();
    fs::write(
        root.join("a.xcss"),
        "@variants Status from '@/dto.ts' as State; .selected { @not-implemented; }",
    )
    .unwrap();
    let bad = run(&["check"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("XC-003"));
    fs::write(
        root.join("app.ts"),
        "import styles, { type Variants } from './a.xcss'; const status: Variants<'State'> = 'inactive';",
    )
    .unwrap();
    let good = run(&["check"]);
    assert!(
        good.status.success(),
        "{}",
        String::from_utf8_lossy(&good.stderr)
    );
    fs::remove_file(root.join("dto.ts")).unwrap();
    let missing = run(&["check"]);
    assert!(
        missing.status.success(),
        "{}",
        String::from_utf8_lossy(&missing.stderr)
    );
    assert!(String::from_utf8_lossy(&missing.stderr).contains("XC-515"));
}

#[test]
fn unused_constants_and_parameters_are_advisory_and_suppressible() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), "$constant = 1px;\n// @xcss-ignore xc-512\n$hidden = 2px;\n@function size($unused: length): length => 1px;\n// @xcss-ignore xc-513\n@injection paint($ignored: length) { color: red; }\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let check = run(&["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "{stderr}");
    assert!(
        stderr
            .contains("a.xcss:1:1: Warning: XC-512 Constant '$constant' is unused in this module."),
        "{stderr}"
    );
    assert!(
        stderr.contains(
            "a.xcss:4:16: Warning: XC-513 Parameter '$unused' is unused in this callable."
        ),
        "{stderr}"
    );
    assert_eq!(stderr.matches("XC-512").count(), 1, "{stderr}");
    assert_eq!(stderr.matches("XC-513").count(), 1, "{stderr}");
    let json = run(&["check", "--warning-inputs"]);
    assert!(
        json.status.success(),
        "{}",
        String::from_utf8_lossy(&json.stderr)
    );
    let inputs: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let warnings = inputs[0]["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 2, "{inputs}");
    assert_eq!(warnings[0]["code"], "XC-512");
    assert_eq!(warnings[1]["code"], "XC-513");
    assert_eq!(warnings[1]["range"]["start"]["character"], 15);
    assert_eq!(warnings[1]["range"]["end"]["character"], 22);
}

#[test]
fn unused_variable_warnings_are_advisory_suppressible_and_in_warning_inputs() {
    let root = sandbox();
    fs::write(
        root.join("a.xcss"),
        "@vars {\n--size = 1px;\n// @xcss-ignore xc-511\n--hidden = 2px;\n}\n.a { --raw: 20px; }\n",
    )
    .unwrap();
    fs::write(root.join("theme.global.xcss"), ":root { --theme: red; }").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let check = run(&["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "{stderr}");
    assert!(
        stderr.contains("a.xcss:2:1: Warning: XC-511 Variable '--size' is unused in this module."),
        "{stderr}"
    );
    assert!(
        stderr.contains("a.xcss:6:6: Warning: XC-511 Variable '--raw' is unused in this module."),
        "{stderr}"
    );
    assert_eq!(stderr.matches("XC-511").count(), 2, "{stderr}");
    let json = run(&["check", "--warning-inputs"]);
    assert!(
        json.status.success(),
        "{}",
        String::from_utf8_lossy(&json.stderr)
    );
    let inputs: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let warnings: Vec<_> = inputs
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|input| input["warnings"].as_array().unwrap())
        .filter(|warning| warning["code"] == "XC-511")
        .collect();
    assert_eq!(warnings.len(), 2, "{inputs}");
    assert_eq!(warnings[0]["range"]["start"]["line"], 1);
    assert_eq!(warnings[0]["range"]["start"]["character"], 0);
    assert_eq!(warnings[0]["range"]["end"]["character"], 6);
    assert_eq!(
        warnings[1]["message"],
        "Variable '--raw' is unused in this module."
    );
}

#[test]
fn check_rejects_unexpected_closing_delimiters_without_css_value_validation() {
    let root = sandbox();
    for prefix in [
        "",
        "@vars { --spacing-0; }\n",
        "@vars { --spacing-0: length = 0px; }\n",
    ] {
        for close in [')', ']'] {
            fs::write(
                root.join("a.xcss"),
                format!("{prefix}.a {{ width: --spacing-0{close}; }}"),
            )
            .unwrap();
            for args in [vec!["check"], vec!["check", "--warning-inputs"]] {
                let output = Command::new(env!("CARGO_BIN_EXE_xcss"))
                    .current_dir(&root)
                    .args(args)
                    .output()
                    .unwrap();
                let stderr = String::from_utf8_lossy(&output.stderr);
                assert!(!output.status.success(), "Accepted {prefix:?} with {close}");
                assert!(stderr.contains("XC-111"), "{stderr}");
            }
        }
    }
}

#[test]
fn unknown_at_rule_warnings_are_coded_suppressible_and_do_not_fail_checks() {
    let root = sandbox();
    fs::write(
        root.join("a.xcss"),
        "// @xcss-ignore xc-505\n@hidden;\n@medai screen {}\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let check = run(&["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "{stderr}");
    assert!(
        stderr.contains("a.xcss:3:1: Warning: XC-505 Unknown at-rule '@medai'."),
        "{stderr}"
    );
    assert!(!stderr.contains("@hidden"));
    let json = run(&["check", "--warning-inputs"]);
    assert!(json.status.success());
    let inputs: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(inputs[0]["warnings"].as_array().unwrap().len(), 1);
    assert_eq!(inputs[0]["warnings"][0]["code"], "XC-505");
    fs::write(root.join("a.xcss"), "@medai screen {}\nbogus;").unwrap();
    assert!(!run(&["check"]).status.success());
}

#[test]
fn check_suppresses_listed_codes_but_compile_still_enforces_them() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), "@injection f($p: number, $q: number) {}\n.a {\n// @xcss-ignore xc-303, xc-302\n@:f(red);\n}\n// @xcss-ignore xc-503\n.empty {}\n.visible {}\n").unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap()
    };
    let check = run(&["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(check.status.success(), "{stderr}");
    assert!(
        !stderr.contains("XC-303") && !stderr.contains("XC-302"),
        "{stderr}"
    );
    assert!(!stderr.contains("'empty'"), "{stderr}");
    assert!(
        stderr.contains("Warning: XC-503 Class 'visible'"),
        "{stderr}"
    );
    let compile = run(&["compile", "a.xcss", "-o", "out.css"]);
    assert!(!compile.status.success());
    assert!(!root.join("out.css").exists());
    fs::write(
        root.join("a.xcss"),
        "// @xcss-ignore xc-212\n.a { @:missing(); }\n.b { @:missing(); }",
    )
    .unwrap();
    let check = run(&["check"]);
    let stderr = String::from_utf8_lossy(&check.stderr);
    assert!(!check.status.success());
    assert_eq!(stderr.matches("XC-212").count(), 1, "{stderr}");
}

#[test]
fn check_renders_shared_argument_messages_without_label_prefixes() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), "@injection f($p: percentage | number) {} @injection g($p: color, $q: color = red) {} .a { @:f(red); @:f(); @:g(); @:missing(); }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args(["check"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success());
    for sentence in [
        "XC-303 Argument of type color is not assignable to parameter of type percentage | number",
        "XC-302 Expected 1 arguments, but got 0",
        "XC-302 Expected 1-2 arguments, but got 0",
        "XC-212 Unknown injection — Unknown callable `missing`",
    ] {
        assert!(stderr.contains(sentence), "{stderr}");
    }
    assert!(!stderr.contains("Argument type mismatch —"));
    assert!(!stderr.contains("Wrong number of arguments —"));
    assert!(stderr.contains("a.xcss:1:"), "{stderr}");
}

#[test]
fn checks_typescript_without_emitting_and_reports_original_locations() {
    let root = sandbox();
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"strict":true},"files":["index.ts"]}"#,
    )
    .unwrap();
    fs::write(
        root.join("a.xcss"),
        "@variants V: .one; .one { color: red; }",
    )
    .unwrap();
    let imports = "import styles, { type Variants } from './a.xcss'; import 'app/helpers'; const n: number = 'ordinary type error';\n";
    fs::write(
        root.join("index.ts"),
        format!("{imports}type Missing = Variants<'Missing'>; const v: Variants<'V'> = 'wrong'; styles.missing;"),
    )
    .unwrap();
    let check = |config: &str| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(["check", "--project", config])
            .output()
            .unwrap()
    };
    let output = check("tsconfig.json");
    assert!(!output.status.success());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.contains("index.ts:2:"), "{message}");
    assert!(
        message.contains("XC-001 Unknown XCSS class — Class 'missing' can't be found in 'a.xcss'."),
        "{message}"
    );
    assert!(
        message.contains(
            "XC-002 Unknown XCSS variant group — 'Missing' is not a variant group in 'a.xcss'."
        ),
        "{message}"
    );
    assert!(
        message.contains("XC-003 Invalid XCSS variant value — Value is not valid for variant group 'V' in 'a.xcss'."),
        "{message}"
    );
    assert_eq!(message.lines().count(), 4, "{message}");
    assert!(!root.join("a.css").exists());
    let dependency = root.join("node_modules/example");
    fs::create_dir_all(dependency.join("dist")).unwrap();
    fs::write(
        dependency.join("package.json"),
        r#"{"types":"dist/index.d.ts"}"#,
    )
    .unwrap();
    fs::write(
        dependency.join("dist/index.d.ts"),
        "export type Variant = 'one';",
    )
    .unwrap();
    fs::write(root.join("index.ts"), format!("{imports}import type {{ Variant }} from 'example'; const v: Variants<'V'> = 'one' as Variant; styles.one;")).unwrap();
    let output = check("tsconfig.json");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn stylesheet_checks_survive_typescript_setup_failures() {
    let root = sandbox();
    fs::write(root.join("index.ts"), "").unwrap();
    fs::write(root.join("bad.ts"), [0xff]).unwrap();
    fs::write(root.join("valid.json"), r#"{"files":["index.ts"]}"#).unwrap();
    fs::write(root.join("malformed.json"), "{ invalid:").unwrap();
    let check = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .arg("check")
            .args(args)
            .output()
            .unwrap()
    };

    for (stylesheet, valid) in [(".a {}", true), ("bogus;", false)] {
        fs::write(root.join("a.xcss"), stylesheet).unwrap();
        for (config, reason) in [(None, None), (Some("valid.json"), Some("bad.ts"))] {
            let output = match config {
                Some(config) => check(&["--project", config]),
                None => check(&[]),
            };
            let message = String::from_utf8_lossy(&output.stderr);
            assert_eq!(output.status.success(), valid, "{message}");
            assert_eq!(
                message.contains("XC-105 Invalid XCSS statement"),
                !valid,
                "{message}"
            );
            let warnings: Vec<_> = message
                .lines()
                .filter(|line| line.starts_with("Warning:"))
                .collect();
            if let Some(reason) = reason {
                assert_eq!(warnings.len(), 1, "{message}");
                assert!(
                    warnings[0]
                        .starts_with("Warning: Couldn't analyze XCSS TypeScript integration: ")
                );
                assert!(warnings[0].contains(reason), "{message}");
            } else {
                assert!(warnings.is_empty(), "{message}");
            }
        }
    }
    fs::write(root.join("bad.ts"), "").unwrap();
    for (stylesheet, valid) in [(".a {}", true), ("bogus;", false)] {
        fs::write(root.join("a.xcss"), stylesheet).unwrap();
        for (config, warning) in [("malformed.json", true), ("valid.json", false)] {
            let output = check(&["--project", config]);
            let message = String::from_utf8_lossy(&output.stderr);
            if warning {
                assert!(!output.status.success(), "{message}");
                assert!(message.contains("malformed.json"), "{message}");
                continue;
            }
            assert_eq!(output.status.success(), valid, "{message}");
            assert_eq!(
                message.contains("XC-105 Invalid XCSS statement"),
                !valid,
                "{message}"
            );
            assert_eq!(
                message
                    .lines()
                    .filter(|line| line.starts_with("Warning:"))
                    .count(),
                usize::from(warning),
                "{message}"
            );
            if warning {
                assert!(message.contains("Property value"), "{message}");
            }
        }
    }
}

fn sandbox() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
        "../../target/cli-tests/{}-{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&path).unwrap();
    fs::canonicalize(path).unwrap()
}
fn run(root: &Path, input: &str, output: &str) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_xcss"))
        .args([
            "compile",
            root.join(input).to_str().unwrap(),
            "--output",
            root.join(output).to_str().unwrap(),
            "--root",
            root.to_str().unwrap(),
        ])
        .output()
        .unwrap()
}
#[test]
fn writes_scoped_css_exports_and_maps() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), ".a { width: --size * 2; }").unwrap();
    let output = run(&root, "a.xcss", "out.css");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let css = fs::read_to_string(root.join("out.css")).unwrap();
    let exports: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root.join("out.exports.json")).unwrap()).unwrap();
    assert!(css.contains(exports["a"].as_str().unwrap()));
    assert!(css.contains("calc(var(--size) * 2)"));
    assert!(root.join("out.css.map").exists());
}
#[test]
fn writes_one_shared_utility_stylesheet_with_imports_and_maps() {
    let root = sandbox();
    fs::write(
        root.join("util.xcss"),
        "@util trim($n: integer = 3) { max-height: $n * 1lh; background: url('./icon.svg'); }",
    )
    .unwrap();
    fs::write(
        root.join("a.xcss"),
        "@import { trim } from './util.xcss'; .a { @:trim; } span { @:trim(4); }",
    )
    .unwrap();
    fs::write(
        root.join("b.xcss"),
        "@import { trim } from './util.xcss'; .b { @:trim(3); }",
    )
    .unwrap();
    let output = run(&root, "a.xcss", "dist/out.css");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let shared = fs::read_to_string(root.join("dist/out.utils.css")).unwrap();
    assert_eq!(shared.matches("._util_trim_3").count(), 1);
    assert!(shared.contains("../icon.svg"));
    assert!(root.join("dist/out.utils.css.map").exists());
    let caller = fs::read_to_string(root.join("dist/out.css")).unwrap();
    assert!(caller.contains("@import \"./out.utils.css\";"));
    assert!(caller.contains("_util_inj_"));
}
#[test]
fn compile_errors_preserve_all_previous_artifacts() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), ".a { @:missing; }").unwrap();
    for name in ["out.css", "out.css.map", "out.exports.json"] {
        fs::write(root.join(name), "previous").unwrap();
    }
    assert!(!run(&root, "a.xcss", "out.css").status.success());
    for name in ["out.css", "out.css.map", "out.exports.json"] {
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "previous");
    }
}

#[test]
fn component_layers_and_cycle_errors_preserve_previous_outputs() {
    let root = sandbox();
    fs::write(root.join("tsconfig.json"), r#"{"compilerOptions":{"strict":true,"jsx":"preserve","module":"esnext","moduleResolution":"bundler"},"files":["app.tsx"]}"#).unwrap();
    fs::write(root.join("a.xcss"), ".root { color: red; }").unwrap();
    fs::write(root.join("b.xcss"), ".root { color: blue; }").unwrap();
    fs::write(
        root.join("a-styles.ts"),
        "import styles from './a.xcss'; export const a = styles;",
    )
    .unwrap();
    fs::write(
        root.join("b-styles.ts"),
        "import styles from './b.xcss'; export const b = styles;",
    )
    .unwrap();
    let prelude = "import { a } from './a-styles'; import { b } from './b-styles'; type ClassName = string & { readonly __xcssClassName__: true }; declare global { namespace JSX { interface IntrinsicElements { div: any } } }";
    fs::write(root.join("app.tsx"), format!("{prelude} function A(props: {{className?: ClassName}}) {{ return <div xClass={{a.root}}/>; }} function B(props: {{className?: ClassName}}) {{ return <A className={{b.root}}/>; }}")).unwrap();
    let output = run(&root, "b.xcss", "out.css");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let css = fs::read_to_string(root.join("out.css")).unwrap();
    assert!(css.contains("@layer layer-1"), "{css}");
    let names = ["out.css", "out.css.map", "out.exports.json"];
    let previous: Vec<_> = names
        .iter()
        .map(|name| fs::read(root.join(name)).unwrap())
        .collect();
    fs::write(root.join("app.tsx"), format!("{prelude} function A(props: {{className?: ClassName}}) {{ return <B className={{a.root}}/>; }} function B(props: {{className?: ClassName}}) {{ return <A className={{b.root}}/>; }}")).unwrap();
    let output = run(&root, "b.xcss", "out.css");
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("XC-010"));
    for (name, previous) in names.iter().zip(previous) {
        assert_eq!(fs::read(root.join(name)).unwrap(), previous);
    }
}
#[test]
fn rejects_sass_and_double_scoped_output() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), "$factor: 2;").unwrap();
    assert!(!run(&root, "a.xcss", "out.css").status.success());
    assert!(!run(&root, "a.xcss", "out.module.css").status.success());
}

#[test]
fn output_can_be_outside_project_root_without_changing_source_identity() {
    let root = sandbox();
    fs::write(root.join("a.xcss"), ".a { background: url('./icon.svg'); }").unwrap();
    let filename = format!(
        "../outside-{}.css",
        root.file_name().unwrap().to_string_lossy()
    );
    let result = run(&root, "a.xcss", &filename);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let css = fs::read_to_string(root.join(filename)).unwrap();
    assert!(
        css.contains(&format!(
            "./{}/icon.svg",
            root.file_name().unwrap().to_string_lossy()
        )),
        "{css}"
    );
}

#[test]
fn tsconfig_aliases_resolve_imports_and_definition_site_assets() {
    let root = sandbox();
    fs::create_dir_all(root.join("src/deep")).unwrap();
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("assets/icon.svg"), "svg").unwrap();
    fs::write(
        root.join("aliases.json"),
        r#"{"compilerOptions":{"paths":{"@styles/*":["src/*"],"@assets/*":["assets/*"]}}}"#,
    )
    .unwrap();
    fs::write(root.join("src/recipe.xcss"), r#"$image = url("@assets/icon.svg?q=1#part"); @injection icon { background: $image; } @util icon-util { mask: url(@assets/icon.svg); }"#).unwrap();
    fs::write(
        root.join("src/deep/main.xcss"),
        r#"@import { icon, icon-util } from "@styles/recipe.xcss"; .a { @:icon-util; @:icon; }"#,
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args([
            "compile",
            "src/deep/main.xcss",
            "-o",
            "out/main.css",
            "--project",
            "aliases.json",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let css = fs::read_to_string(root.join("out/main.css")).unwrap();
    assert!(css.contains("../assets/icon.svg?q=1#part"), "{css}");
    let css = fs::read_to_string(root.join("out/main.utils.css")).unwrap();
    assert!(css.contains("../assets/icon.svg"), "{css}");
    fs::write(
        root.join("tsconfig.json"),
        fs::read(root.join("aliases.json")).unwrap(),
    )
    .unwrap();
    let checked = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .arg("check")
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    fs::remove_file(root.join("assets/icon.svg")).unwrap();
    let checked = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .arg("check")
        .output()
        .unwrap();
    assert!(!checked.status.success());
    assert!(
        String::from_utf8_lossy(&checked.stderr).contains("Cannot resolve tsconfig paths alias")
    );
}

#[test]
fn cli_requires_explicit_aliases_and_valid_selected_config() {
    let root = sandbox();
    fs::write(
        root.join("recipe.xcss"),
        "@injection recipe { color: red; }",
    )
    .unwrap();
    fs::write(
        root.join("main.xcss"),
        r#"@import { recipe } from "@/recipe.xcss"; .a { @:recipe; }"#,
    )
    .unwrap();
    let invoke = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(["compile", "main.xcss", "-o", "out/main.css"])
            .args(extra)
            .output()
            .unwrap()
    };
    assert!(!invoke(&[]).status.success());
    fs::write(
        root.join("tsconfig.json"),
        r#"{"compilerOptions":{"paths":{"@/*":["./*"]}}}"#,
    )
    .unwrap();
    assert!(invoke(&[]).status.success());
    let result = invoke(&["--project", "missing.json"]);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("missing.json"));
}

#[test]
fn cross_figma_import_overwrites_and_preserves_outputs_on_invalid_input() {
    let root = sandbox();
    fs::write(
        root.join("xcss.config.json"),
        r#"{"cross-figma":{"output":"src/figma"}}"#,
    )
    .unwrap();
    let snapshot = root.join("snapshot.json");
    fs::write(&snapshot, r#"{"format":"crossfigma.snapshot","version":1,"collections":[],"variables":[],"styles":{"text":[{"name":"Body","fontName":{"family":"Inter","style":"Regular"},"fontSize":16}],"paint":[],"effect":[],"grid":[]}}"#).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(["cross-figma", "import", "snapshot.json"])
            .output()
            .unwrap()
    };
    let result = run();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let globals = root.join("src/figma/tokens.gen.xcss");
    fs::write(&globals, "old").unwrap();
    assert!(run().status.success());
    assert_eq!(fs::read_to_string(&globals).unwrap(), ":root {\n}\n");
    assert!(!root.join("src/figma/themes.xcss").exists());
    assert!(!root.join("src/figma/themes.gen.xcss").exists());
    fs::write(root.join("entry.xcss"),"@import './src/figma/tokens.gen.xcss'; @import { Body } from './src/figma/typography.gen.xcss'; .body { @:Body; }").unwrap();
    let compile = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args(["compile", "entry.xcss", "--output", "out.css"])
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    fs::write(
        root.join("xcss.config.json"),
        r#"{"cross-figma":{"output":"src/figma","themes":{"Dark":{"modes":{}}}}}"#,
    )
    .unwrap();
    assert!(run().status.success());
    let themes = root.join("src/figma/themes.gen.xcss");
    assert_eq!(
        fs::read_to_string(&themes).unwrap(),
        "[data-theme=\"Dark\"] {\n}\n"
    );
    fs::write(root.join("entry.xcss"),"@import './src/figma/tokens.gen.xcss'; @import './src/figma/themes.gen.xcss'; @import { Body } from './src/figma/typography.gen.xcss'; .body { @:Body; }").unwrap();
    let compile = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args(["compile", "entry.xcss", "--output", "out.css"])
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    fs::write(root.join("src/figma/themes.xcss"), "legacy themes").unwrap();
    fs::write(
        root.join("xcss.config.json"),
        r#"{"cross-figma":{"output":"src/figma","themes":{}}}"#,
    )
    .unwrap();
    assert!(run().status.success());
    assert_eq!(
        fs::read_to_string(&themes).unwrap(),
        "[data-theme=\"Dark\"] {\n}\n"
    );
    assert_eq!(
        fs::read_to_string(root.join("src/figma/themes.xcss")).unwrap(),
        "legacy themes"
    );
    fs::write(&snapshot, "{}").unwrap();
    assert!(!run().status.success());
    assert_eq!(fs::read_to_string(&globals).unwrap(), ":root {\n}\n");
}

#[test]
fn cross_figma_custom_filenames_apply_to_import_update_and_compile() {
    let root = sandbox();
    let mut config = serde_json::json!({"cross-figma": {
        "output":"src/figma",
        "fileNames":{"tokens":"Design.global","themes":"Modes.global","typography":"Type","media":"responsive.global"},
        "screens":{"tablet":{"media":"(width < 1000px)","modes":{}}},
        "themes":{"dark":{"modes":{}}}
    }});
    let config_path = root.join("xcss.config.json");
    fs::write(&config_path, config.to_string()).unwrap();
    let mut snapshot = serde_json::json!({"format":"crossfigma.snapshot","version":1,
        "collections":[{"id":"c","name":"Tokens","defaultModeId":"base","modes":[{"modeId":"base","name":"Base"}]}],
        "variables":[{"id":"v","name":"Width","variableCollectionId":"c","resolvedType":"FLOAT","valuesByMode":{"base":16}}],
        "styles":{"text":[{"name":"Body","fontSize":16}]}
    });
    fs::write(root.join("snapshot.json"), snapshot.to_string()).unwrap();
    let run = |args: &[&str]| {
        let result = Command::new(env!("CARGO_BIN_EXE_xcss"))
            .current_dir(&root)
            .args(args)
            .output()
            .unwrap();
        result
    };
    let imported = run(&["cross-figma", "import", "snapshot.json"]);
    assert!(
        imported.status.success(),
        "{}",
        String::from_utf8_lossy(&imported.stderr)
    );
    for file in [
        "Design.global.gen.xcss",
        "Modes.global.gen.xcss",
        "Type.gen.xcss",
        "tablet-responsive.global.gen.xcss",
    ] {
        assert!(root.join("src/figma").join(file).exists(), "{file}");
    }
    assert!(!root.join("src/figma/tokens.gen.xcss").exists());
    let source = "@import './src/figma/Design.global.gen.xcss'; @import { Body } from './src/figma/Type.gen.xcss'; .body { width: --Width; @:Body; }";
    fs::write(root.join("entry.xcss"), source).unwrap();
    let compiled = run(&["compile", "entry.xcss", "--output", "out.css"]);
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(
        fs::read_to_string(root.join("out.css"))
            .unwrap()
            .contains("--Width: 16px")
    );

    // Filename changes preserve obsolete outputs and application imports.
    config["cross-figma"]["fileNames"]["tokens"] = "Next.global".into();
    fs::write(&config_path, config.to_string()).unwrap();
    let updated = run(&["cross-figma", "update", "snapshot.json"]);
    assert!(
        updated.status.success(),
        "{}",
        String::from_utf8_lossy(&updated.stderr)
    );
    assert!(root.join("src/figma/Next.global.gen.xcss").exists());
    assert!(root.join("src/figma/Design.global.gen.xcss").exists());
    assert_eq!(fs::read_to_string(root.join("entry.xcss")).unwrap(), source);
    fs::remove_file(root.join("src/figma/Design.global.gen.xcss")).unwrap();
    fs::write(
        root.join("entry.xcss"),
        source.replace("Design.global", "Next.global"),
    )
    .unwrap();
    snapshot["variables"][0]["name"] = "Size".into();
    fs::write(root.join("snapshot.json"), snapshot.to_string()).unwrap();
    let updated = run(&["cross-figma", "update", "snapshot.json"]);
    assert!(
        updated.status.success(),
        "{}",
        String::from_utf8_lossy(&updated.stderr)
    );
    assert!(
        fs::read_to_string(root.join("entry.xcss"))
            .unwrap()
            .contains("width: --Size;")
    );
    let compiled = run(&["compile", "entry.xcss", "--output", "out.css"]);
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    assert!(
        fs::read_to_string(root.join("out.css"))
            .unwrap()
            .contains("--Size: 16px")
    );

    let output = root.join("src/figma");
    let before = fs::read_dir(&output)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            (path.clone(), fs::read(path).unwrap())
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    let consumer = fs::read(root.join("entry.xcss")).unwrap();
    for invalid in [
        serde_json::json!({"tokens":"../escape"}),
        serde_json::json!({"tokens":"TYPE","typography":"Type"}),
        serde_json::json!({"tokens":"tablet-media"}),
        serde_json::json!({"tokens":42}),
    ] {
        config["cross-figma"]["fileNames"] = invalid;
        fs::write(&config_path, config.to_string()).unwrap();
        for command in ["import", "update"] {
            let result = run(&["cross-figma", command, "snapshot.json"]);
            assert!(!result.status.success());
            for (path, bytes) in &before {
                assert_eq!(fs::read(path).unwrap(), *bytes);
            }
            assert_eq!(fs::read_dir(&output).unwrap().count(), before.len());
            assert_eq!(fs::read(root.join("entry.xcss")).unwrap(), consumer);
        }
    }
    assert!(!root.join("src/escape.gen.xcss").exists());
}

#[test]
fn cross_figma_receiver_contract() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, Instant};
    let root = sandbox();
    fs::write(
        root.join("xcss.config.json"),
        r#"{"cross-figma":{"output":"generated","fileNames":{"tokens":"received.global"}}}"#,
    )
    .unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args(["cross-figma", "receive"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    struct Cleanup(std::process::Child);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    let mut cleanup = Cleanup(child);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if TcpStream::connect("127.0.0.1:38473").is_ok() {
            break;
        }
        assert!(Instant::now() < deadline, "receiver did not start");
        std::thread::sleep(Duration::from_millis(25));
    }
    let send = |method: &str, path: &str, body: &str| {
        let mut stream = TcpStream::connect("127.0.0.1:38473").unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(stream,"{method} {path} HTTP/1.1\r\nHost: localhost\r\nOrigin: null\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        response
    };
    let health = send("GET", "/health", "");
    assert!(
        health.contains("200 OK")
            && health.contains("CrossBreeze")
            && health.contains("protocolVersion"),
        "{health}"
    );
    let options = send("OPTIONS", "/design-tokens", "");
    assert!(
        options.contains("204")
            && options
                .to_lowercase()
                .contains("access-control-allow-origin: *"),
        "{options}"
    );
    assert!(send("POST", "/design-tokens", "{}").contains("400"));
    let body = r#"{"format":"crossfigma.snapshot","version":1,"collections":[],"variables":[],"styles":{"text":[]}}"#;
    assert!(send("POST", "/design-tokens", body).contains("200 OK"));
    assert!(root.join("generated/received.global.gen.xcss").exists());
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = cleanup.0.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn compiles_imported_value_functions() {
    let root = sandbox();
    fs::write(
        root.join("functions.xcss"),
        "@function columns($n: integer) => repeat($n, minmax(0, 1fr));",
    )
    .unwrap();
    fs::write(root.join("main.xcss"), "@import { columns } from './functions.xcss'; .grid { grid-template-columns: @:columns(3); }").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_xcss"))
        .current_dir(&root)
        .args(["compile", "main.xcss", "-o", "out.css"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let css = fs::read_to_string(root.join("out.css")).unwrap();
    assert!(css.contains("repeat(3, minmax(0, 1fr))"), "{css}");
    assert!(!css.contains("@function"));
}

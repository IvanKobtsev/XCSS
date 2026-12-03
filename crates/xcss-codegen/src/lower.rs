use super::*;
fn conditional(header: &str) -> bool {
    matches!(
        header
            .split(|c: char| c.is_whitespace() || c == '(' || c == '/')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "@media"
            | "@supports"
            | "@container"
            | "@scope"
            | "@starting-style"
            | "@document"
            | "@-moz-document"
    )
}
#[derive(Clone, Default)]
pub(super) struct Frame {
    pub parameters: BTreeMap<SymbolId, Mapped>,
    pub content: Option<Box<Content>>,
}
#[derive(Clone)]
pub(super) struct Content {
    file: FileId,
    nodes: Vec<Node>,
    frame: Frame,
}
#[derive(Clone)]
struct Statement {
    unlayered: bool,
    kind: NodeKind,
    header: Mapped,
    children: Option<Vec<Statement>>,
    origin: Location,
    preserve_content: bool,
}
pub(super) struct Lowerer<'a> {
    pub cascade_level: u32,
    pub cascade_max: u32,
    pub omit_layer_order: bool,
    unlayered: bool,
    pub snapshot: &'a AnalysisSnapshot,
    pub entry: &'a FileId,
    pub output_identity: &'a str,
    pub source_root: Option<&'a str>,
    pub asset_resolutions: Option<&'a AssetResolutions>,
    pub sources: BTreeSet<FileId>,
    pub properties: BTreeMap<String, String>,
    pub state_attributes: BTreeMap<String, String>,
    pub diagnostics: Vec<Diagnostic>,
    pub registrations: BTreeSet<SymbolId>,
    pub globals: BTreeMap<String, String>,
    pub native_imports: BTreeSet<String>,
    pub constant_depth: usize,
    pub constant_expansions: usize,
    pub utilities: BTreeMap<String, Mapped>,
    pub utility_order: Vec<String>,
    pub utility_classes: BTreeMap<String, Vec<String>>,
    pub utility_names: BTreeMap<String, (String, String)>,
    pub utility_output_identity: &'a str,
    selector: Option<String>,
    conditions: Vec<(Mapped, Location)>,
    injected_utils: Mapped,
    util_depth: usize,
    count: usize,
}
impl<'a> Lowerer<'a> {
    pub fn new(
        snapshot: &'a AnalysisSnapshot,
        entry: &'a FileId,
        output_identity: &'a str,
        source_root: Option<&'a str>,
    ) -> Self {
        Self {
            cascade_level: 0,
            cascade_max: 0,
            omit_layer_order: false,
            unlayered: false,
            snapshot,
            entry,
            output_identity,
            source_root,
            asset_resolutions: None,
            sources: BTreeSet::new(),
            properties: BTreeMap::new(),
            state_attributes: BTreeMap::new(),
            diagnostics: Vec::new(),
            registrations: BTreeSet::new(),
            globals: BTreeMap::new(),
            native_imports: BTreeSet::new(),
            constant_depth: 0,
            constant_expansions: 0,
            utilities: BTreeMap::new(),
            utility_order: Vec::new(),
            utility_classes: BTreeMap::new(),
            utility_names: BTreeMap::new(),
            utility_output_identity: output_identity,
            selector: None,
            conditions: Vec::new(),
            injected_utils: Mapped::default(),
            util_depth: 0,
            count: 0,
        }
    }
    pub fn asset_url(
        &self,
        file: &FileId,
        url: &str,
        range: TextRange,
    ) -> Result<String, Vec<Diagnostic>> {
        let decoded = xcss_syntax::ast::decode_identifier(url);
        if let Some(resolution) = self
            .asset_resolutions
            .and_then(|m| m.get(file))
            .and_then(|m| m.get(&decoded))
        {
            let target = resolution.as_ref().map_err(|error| {
                vec![Diagnostic::error(
                    "generate.asset-alias",
                    file,
                    range,
                    error,
                )]
            })?;
            let root = self.source_root.unwrap_or("");
            let source = FileId(if root.is_empty() {
                "__xcss_assets__.xcss".into()
            } else {
                format!("{root}/__xcss_assets__.xcss")
            });
            return Ok(values::rebase(&source, self.output_identity, target));
        }
        let source = self
            .source_root
            .map(|root| FileId(format!("{root}/{}", file.0)))
            .unwrap_or_else(|| file.clone());
        Ok(values::rebase(&source, self.output_identity, url))
    }
    pub fn module(&mut self) -> Result<Mapped, Vec<Diagnostic>> {
        let parse = self.snapshot.syntax(self.entry).unwrap();
        let statements = self.nodes(self.entry, &parse.tree.children, &Frame::default(), 0)?;
        let statements = self.flatten(statements, None, 0)?;
        let mut out = Mapped::default();
        // Registrations are gathered while lowering, including references captured by injections.
        let registrations = self.registrations.clone();
        let mut registrations_text = Mapped::default();
        for id in registrations {
            registrations_text.append(&registration::emit(self, id)?);
        }
        for source in &self.sources {
            if let Some(parse) = self.snapshot.syntax(source) {
                for token in parse.tokens.iter().filter(|t| {
                    t.kind == xcss_syntax::TokenKind::Comment
                        && parse.slice(t.range).starts_with("/*!")
                }) {
                    out.push(
                        parse.slice(token.range),
                        &Location {
                            file: source.clone(),
                            range: token.range,
                        },
                    );
                    out.push(
                        "\n",
                        &Location {
                            file: source.clone(),
                            range: token.range,
                        },
                    );
                }
            }
        }
        // Native @imports must precede registrations and ordinary rules.
        let origin = Location {
            file: self.entry.clone(),
            range: TextRange::default(),
        };
        for statement in statements.iter().filter(|s| {
            s.kind == NodeKind::Import || s.header.text.trim_start().starts_with("@charset ")
        }) {
            self.print(statement, &mut out);
        }
        out.append(&registrations_text);
        let order = (0..=self.cascade_max)
            .map(|level| format!("layer-{level}"))
            .collect::<Vec<_>>()
            .join(", ");
        if !self.omit_layer_order {
            out.push(&format!("@layer {order};\n"), &origin);
        }
        let mut layered = false;
        for statement in statements.iter().filter(|s| {
            s.kind != NodeKind::Import && !s.header.text.trim_start().starts_with("@charset ")
        }) {
            let needs_layer = !self.entry.is_global() && !statement.unlayered;
            if layered != needs_layer {
                if layered {
                    out.push("}\n", &origin);
                }
                if needs_layer {
                    out.push(
                        &format!("@layer layer-{} {{\n", self.cascade_level),
                        &origin,
                    );
                }
                layered = needs_layer;
            }
            self.print(statement, &mut out);
        }
        if layered {
            out.push("}\n", &origin);
        }
        out.append(&self.injected_utils);
        Ok(out)
    }

    fn expanded_selector(
        &mut self,
        parent: Option<&Mapped>,
        child: &Mapped,
        origin: &Location,
    ) -> Result<Mapped, Vec<Diagnostic>> {
        let mut rewritten = Mapped::default();
        let mut cursor = 0;
        for state in xcss_syntax::state_selectors(&child.text) {
            rewritten.append(&child.slice(TextRange::new(cursor, state.range.start)));
            let attribute = xcss_source::state_attribute(self.entry, &state.name);
            self.state_attributes
                .insert(state.name.clone(), attribute.clone());
            let attach =
                parent.is_some() && xcss_syntax::state_attaches(&child.text, state.range.start);
            let location = child
                .origin_at(state.range.start)
                .unwrap_or_else(|| origin.clone());
            rewritten.push(
                &format!("{}[{}='true']", if attach { "&" } else { "" }, attribute),
                &location,
            );
            cursor = state.range.end;
        }
        rewritten.append(&child.slice(TextRange::new(cursor, child.text.len())));
        let child = &rewritten;
        let mut budget = 100_000usize.saturating_sub(self.count);
        let expanded = xcss_syntax::expand_selectors(
            parent.map(|p| p.text.as_str()),
            &child.text,
            &mut budget,
        )
        .map_err(|message| {
            vec![Diagnostic::error(
                if message.starts_with("Selector expansion exceeds") {
                    "generate.expansion-limit"
                } else {
                    "generate.selector"
                },
                &origin.file,
                origin.range,
                message,
            )]
        })?;
        self.count = 100_000 - budget;
        let mut out = Mapped::default();
        let mut cursor = 0;
        for span in expanded.spans {
            out.push(&expanded.text[cursor..span.generated.start], origin);
            let source = if span.parent { parent.unwrap() } else { child };
            out.append(&source.slice(span.source));
            cursor = span.generated.end;
        }
        out.push(&expanded.text[cursor..], origin);
        Ok(out)
    }

    fn flatten(
        &mut self,
        statements: Vec<Statement>,
        parent: Option<&Mapped>,
        depth: usize,
    ) -> Result<Vec<Statement>, Vec<Diagnostic>> {
        let mut out = Vec::new();
        let mut declarations = Vec::new();
        for mut statement in statements {
            if depth >= 128 {
                return Err(vec![Diagnostic::error(
                    "generate.expansion-limit",
                    &statement.origin.file,
                    statement.origin.range,
                    "Rule flattening exceeds the depth limit",
                )]);
            }
            if parent.is_some() && matches!(statement.kind, NodeKind::Declaration | NodeKind::Raw) {
                if declarations
                    .first()
                    .is_some_and(|s: &Statement| s.unlayered != statement.unlayered)
                {
                    Self::flush_declarations(parent, &mut declarations, &mut out);
                }
                declarations.push(statement);
                continue;
            }
            Self::flush_declarations(parent, &mut declarations, &mut out);
            if statement.kind == NodeKind::Rule {
                let header =
                    self.expanded_selector(parent, &statement.header, &statement.origin)?;
                let mut children = statement.children.take().unwrap_or_default();
                if xcss_syntax::selector_needs_content(&header.text)
                    && !children.iter().any(|s| {
                        s.kind == NodeKind::Declaration
                            && s.header
                                .text
                                .split_once(':')
                                .is_some_and(|(p, _)| p.trim().eq_ignore_ascii_case("content"))
                    })
                {
                    let mut declaration = Mapped::default();
                    declaration.push("content: ''", &statement.origin);
                    children.insert(
                        0,
                        Statement {
                            unlayered: statement.unlayered,
                            kind: NodeKind::Declaration,
                            header: declaration,
                            children: None,
                            origin: statement.origin.clone(),
                            preserve_content: false,
                        },
                    );
                }
                let flattened = self.flatten(children, Some(&header), depth + 1)?;
                if flattened.is_empty() {
                    // CSS Modules must still discover classes on empty rules.
                    statement.header = header;
                    statement.children = Some(Vec::new());
                    out.push(statement);
                } else {
                    out.extend(flattened);
                }
            } else if statement.kind == NodeKind::AtRule && statement.children.is_some() {
                let keyword = statement
                    .header
                    .text
                    .split(|c: char| c.is_whitespace() || matches!(c, '(' | '/'))
                    .next()
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(
                    keyword.as_str(),
                    "@media"
                        | "@supports"
                        | "@container"
                        | "@layer"
                        | "@scope"
                        | "@starting-style"
                        | "@document"
                        | "@-moz-document"
                ) {
                    if keyword == "@scope"
                        && parent.is_some()
                        && statement.header.text.contains('&')
                    {
                        statement.header =
                            self.expanded_selector(parent, &statement.header, &statement.origin)?;
                    }
                    statement.children = Some(self.flatten(
                        statement.children.take().unwrap(),
                        parent,
                        depth + 1,
                    )?);
                }
                // Keyframes and declaration-only/unknown at-rules are opaque.
                if conditional(&statement.header.text) || keyword == "@layer" {
                    // Lift opt-outs through conditions without changing their order or predicates.
                    let mut group: Option<Statement> = None;
                    for child in statement.children.take().unwrap_or_default() {
                        if keyword == "@layer" && child.unlayered {
                            if let Some(group) = group.take() {
                                out.push(group);
                            }
                            out.push(child);
                            continue;
                        }
                        if group
                            .as_ref()
                            .is_some_and(|g| g.unlayered != child.unlayered)
                        {
                            out.push(group.take().unwrap());
                        }
                        let g = group.get_or_insert_with(|| {
                            let mut g = statement.clone();
                            g.unlayered = child.unlayered;
                            g.children = Some(Vec::new());
                            g
                        });
                        g.children.as_mut().unwrap().push(child);
                    }
                    if let Some(group) = group {
                        out.push(group);
                    }
                } else {
                    out.push(statement);
                }
            } else {
                out.push(statement);
            }
        }
        Self::flush_declarations(parent, &mut declarations, &mut out);
        Ok(out)
    }

    fn flush_declarations(
        parent: Option<&Mapped>,
        declarations: &mut Vec<Statement>,
        out: &mut Vec<Statement>,
    ) {
        if declarations.is_empty() {
            return;
        }
        out.push(Statement {
            unlayered: declarations[0].unlayered,
            kind: NodeKind::Rule,
            header: parent.unwrap().clone(),
            origin: declarations[0].origin.clone(),
            children: Some(std::mem::take(declarations)),
            preserve_content: false,
        });
    }

    fn nodes(
        &mut self,
        file: &FileId,
        nodes: &[Node],
        frame: &Frame,
        depth: usize,
    ) -> Result<Vec<Statement>, Vec<Diagnostic>> {
        self.sources.insert(file.clone());
        let parse = self.snapshot.syntax(file).unwrap();
        let mut out = Vec::new();
        for node in nodes {
            let origin = Location {
                file: file.clone(),
                range: node.header,
            };
            self.count += 1;
            if depth >= 128 || self.count > 100_000 {
                return Err(vec![Diagnostic::error(
                    "generate.expansion-limit",
                    file,
                    node.header,
                    "Injection expansion exceeds the depth or statement limit",
                )]);
            }
            if node.kind == NodeKind::AtRule && parse.at_rule_name(node) == Some("unlayered") {
                let old = self.unlayered;
                self.unlayered = true;
                let result = self.nodes(file, &node.children, frame, depth + 1);
                self.unlayered = old;
                out.extend(result?);
                continue;
            }
            if self.unlayered
                && match node.kind {
                    NodeKind::Rule | NodeKind::Call | NodeKind::Content | NodeKind::Constant => {
                        false
                    }
                    NodeKind::Declaration => self.selector.is_none(),
                    NodeKind::AtRule => !conditional(parse.slice(node.header)),
                    _ => true,
                }
            {
                return Err(vec![Diagnostic::error(
                    "generate.unlayered-rule",
                    file,
                    node.header,
                    "@unlayered permits only selector rules, declarations within selectors, and conditional groups",
                )]);
            }
            match node.kind {
                NodeKind::Raw => {
                    let range = node.raw_body().unwrap();
                    let body = parse.slice(range).to_owned();
                    // Exact definition identities avoid collisions across merged artifacts.
                    let identity: String = file.0.bytes().map(|b| format!("{b:02x}")).collect();
                    let mut marker =
                        format!("@--xcss-raw-{identity}-{}-{}", range.start, range.end);
                    while self.snapshot.files().any(|f| {
                        let source = self.snapshot.syntax(f).unwrap();
                        source.source.text().contains(&marker)
                            || source.tokens.iter().any(|t| {
                                t.kind == xcss_syntax::TokenKind::Word
                                    && xcss_syntax::ast::decode_identifier(source.token_text(t))
                                        == marker[1..]
                            })
                    }) {
                        marker.push('x');
                    }
                    let location = Location {
                        file: file.clone(),
                        range,
                    };
                    let mut header = Mapped::default();
                    header.push(&marker, &location);
                    header.raw.insert(marker, (body, location));
                    out.push(Statement {
                        unlayered: self.unlayered,
                        kind: NodeKind::Raw,
                        header,
                        children: None,
                        origin,
                        preserve_content: false,
                    });
                }
                NodeKind::Vars => {
                    for variable in node.children.iter() {
                        if variable.kind == NodeKind::Raw {
                            out.extend(self.nodes(
                                file,
                                std::slice::from_ref(variable),
                                frame,
                                depth,
                            )?);
                            continue;
                        }
                        if let Some(syntax) = parse.variable(variable)
                            && let Some(symbol) = self.snapshot.symbol_at(file, syntax.range.start)
                        {
                            self.registrations.insert(symbol.id);
                        }
                    }
                }
                NodeKind::Injection
                | NodeKind::Function
                | NodeKind::Util
                | NodeKind::Constant
                | NodeKind::Variants
                | NodeKind::NotImplemented => {}
                NodeKind::Import if parse.injection_import(node).is_some() => {}
                NodeKind::Call => {
                    let Some(target) = self.snapshot.resolved_call(file, node) else {
                        return Err(vec![Diagnostic::error(
                            "generate.unresolved-call",
                            file,
                            node.header,
                            "Injection call has no analyzed target",
                        )]);
                    };
                    let (definition, body) = self.snapshot.injection_definition(target).unwrap();
                    let def_file = definition.source.id.clone();
                    let syntax = parse.call(node).unwrap();
                    let signature = self.snapshot.signature(target).unwrap();
                    let definition_syntax = definition.injection(body).unwrap();
                    let call_output = self.output_identity;
                    if body.kind == NodeKind::Util
                        && self.util_depth == 0
                        && !syntax.as_injection
                        && self
                            .selector
                            .as_ref()
                            .is_some_and(|s| !composition_classes(s).is_empty())
                    {
                        self.output_identity = self.utility_output_identity;
                    }
                    let mut call_frame = Frame::default();
                    for (index, parameter) in signature.parameters.iter().enumerate() {
                        let value = if let Some(argument) = syntax.arguments.get(index) {
                            values::render(
                                self,
                                parse,
                                argument,
                                frame,
                                values::Context::default(),
                            )?
                        } else {
                            let parameter_syntax = &definition_syntax.parameters[index];
                            let Some(default) = parameter_syntax.default else {
                                return Err(vec![Diagnostic::error(
                                    "generate.argument",
                                    file,
                                    node.header,
                                    "Missing required injection argument",
                                )]);
                            };
                            let start = parameter_syntax.range.end
                                + definition.source.text()
                                    [parameter_syntax.range.end..body.header.end]
                                    .find('=')
                                    .unwrap()
                                + 1;
                            let end = start
                                + definition.source.text()[start..body.header.end]
                                    .find(default)
                                    .unwrap_or(0)
                                + default.len();
                            let range = TextRange::new(end - default.len(), end);
                            values::render(
                                self,
                                definition,
                                &definition.value(range),
                                &call_frame,
                                values::Context::default(),
                            )?
                        };
                        call_frame.parameters.insert(parameter.symbol, value);
                    }
                    if node.block.is_some() {
                        call_frame.content = Some(Box::new(Content {
                            file: file.clone(),
                            nodes: node.children.clone(),
                            frame: frame.clone(),
                        }));
                    }
                    let is_util = body.kind == NodeKind::Util;
                    if is_util && self.util_depth == 0 {
                        self.utility(
                            target,
                            &call_frame,
                            depth,
                            &origin,
                            call_output,
                            syntax.as_injection,
                        )?;
                    } else {
                        out.extend(self.nodes(
                            &def_file,
                            &body.children,
                            &call_frame,
                            depth + 1,
                        )?);
                        self.output_identity = call_output;
                    }
                }
                NodeKind::Content => {
                    if let Some(content) = &frame.content {
                        out.extend(self.nodes(
                            &content.file,
                            &content.nodes,
                            &content.frame,
                            depth + 1,
                        )?);
                    }
                }
                NodeKind::Declaration => {
                    let Some(declaration) = parse.declaration(node) else {
                        continue;
                    };
                    let mut header = Mapped::default();
                    let property = values::property_name(
                        self,
                        file,
                        declaration.property,
                        declaration.property_range,
                    );
                    header.push(
                        &property,
                        &Location {
                            file: file.clone(),
                            range: declaration.property_range,
                        },
                    );
                    header.push(": ", &origin);
                    let value = if declaration.property.eq_ignore_ascii_case("transition") {
                        values::transition(self, parse, &declaration.value, frame)?
                    } else {
                        values::render(
                            self,
                            parse,
                            &declaration.value,
                            frame,
                            values::Context {
                                name: declaration
                                    .property
                                    .eq_ignore_ascii_case("transition-property"),
                                arithmetic: !matches!(
                                    declaration.property.to_ascii_lowercase().as_str(),
                                    "font"
                                        | "font-family"
                                        | "border-radius"
                                        | "background"
                                        | "background-position"
                                        | "background-size"
                                        | "grid-area"
                                        | "grid-row"
                                        | "grid-column"
                                ),
                                math: false,
                            },
                        )?
                    };
                    header.append(&value);
                    out.push(Statement {
                        unlayered: self.unlayered,
                        kind: node.kind,
                        header,
                        children: None,
                        origin,
                        preserve_content:declaration.property.eq_ignore_ascii_case("content") && matches!(&declaration.value.kind,xcss_syntax::ast::ValueKind::Sequence(parts) if parts.len()==1 && parse.slice(parts[0].range)=="preserve"),
                    });
                }
                _ => {
                    let mut header = Mapped::default();
                    let cleaned_header = without_line_comments(parse.slice(node.header));
                    let raw = cleaned_header.trim();
                    if node.kind == NodeKind::Rule {
                        let normalized = normalize_selector(raw);
                        let start = node.header.start + cleaned_header.len()
                            - cleaned_header.trim_start().len();
                        let selector_origin = Location {
                            file: file.clone(),
                            range: TextRange::new(start, start + raw.len()),
                        };
                        header.push(&normalized, &selector_origin);
                    } else if let Some(keyframes) = parse.keyframes(node).filter(|k| k.scope_switch)
                    {
                        if keyframes.global {
                            let decoded = xcss_syntax::ast::decode_identifier(keyframes.name);
                            let placeholder = global_keyframe(&decoded);
                            self.globals.insert(placeholder.clone(), decoded);
                            header.push(&format!("@{} {placeholder}", keyframes.keyword), &origin);
                        } else {
                            header.push(
                                &format!("@{} {}", keyframes.keyword, keyframes.literal),
                                &origin,
                            );
                        }
                    } else if node.kind == NodeKind::Import
                        && native_import_string(parse, node).is_some()
                    {
                        let token = native_import_string(parse, node).unwrap();
                        header.push(
                            &parse.source.text()[node.header.start..token.range.start],
                            &origin,
                        );
                        let url = self.asset_url(
                            file,
                            parse.token_text(token).trim_matches(['\'', '"']),
                            token.range,
                        )?;
                        header.push(
                            &serde_json::to_string(&url).unwrap(),
                            &Location {
                                file: file.clone(),
                                range: token.range,
                            },
                        );
                        header.push(
                            &parse.source.text()[token.range.end..node.header.end],
                            &origin,
                        );
                    } else {
                        header = values::render(
                            self,
                            parse,
                            &parse.value(node.header),
                            frame,
                            values::Context {
                                name: true,
                                arithmetic: false,
                                math: false,
                            },
                        )?;
                    }
                    let old_selector = self.selector.clone();
                    let old_conditions = self.conditions.len();
                    if self.util_depth == 0 {
                        if node.kind == NodeKind::Rule {
                            let mut parent = Mapped::default();
                            if let Some(text) = &old_selector {
                                parent.push(text, &origin);
                            }
                            self.selector = Some(
                                self.expanded_selector(
                                    old_selector.as_ref().map(|_| &parent),
                                    &header,
                                    &origin,
                                )?
                                .text,
                            );
                        } else if node.kind == NodeKind::AtRule
                            && node.block.is_some()
                            && !header.text.trim_start().starts_with("@layer")
                        {
                            self.conditions.push((header.clone(), origin.clone()));
                        }
                    }
                    let children = if node.block.is_some() {
                        Some(self.nodes(file, &node.children, frame, depth)?)
                    } else {
                        None
                    };
                    self.selector = old_selector;
                    self.conditions.truncate(old_conditions);
                    if node.kind == NodeKind::Import {
                        let parsed =
                            xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
                                file.clone(),
                                0,
                                format!("{};", header.text),
                            )));
                        if let Some(import) = parsed
                            .tokens
                            .iter()
                            .filter(|t| {
                                !matches!(
                                    t.kind,
                                    xcss_syntax::TokenKind::Whitespace
                                        | xcss_syntax::TokenKind::Comment
                                )
                            })
                            .nth(2)
                        {
                            if import.kind == xcss_syntax::TokenKind::String {
                                self.native_imports.insert(
                                    parsed.token_text(import).trim_matches(['\'', '"']).into(),
                                );
                            } else if parsed.token_text(import).eq_ignore_ascii_case("url")
                                && let Some(start) = header.text.find('(')
                                && let Some(end) = header.text[start + 1..].find(')')
                            {
                                self.native_imports.insert(
                                    header.text[start + 1..start + 1 + end]
                                        .trim()
                                        .trim_matches(['\'', '"'])
                                        .into(),
                                );
                            }
                        }
                    }
                    out.push(Statement {
                        unlayered: self.unlayered,
                        kind: node.kind,
                        header,
                        children,
                        origin,
                        preserve_content: false,
                    });
                }
            }
        }
        Ok(out)
    }
    fn utility(
        &mut self,
        target: SymbolId,
        call_frame: &Frame,
        depth: usize,
        origin: &Location,
        call_output: &'a str,
        as_injection: bool,
    ) -> Result<(), Vec<Diagnostic>> {
        let (definition, body) = self.snapshot.injection_definition(target).unwrap();
        let def_file = definition.source.id.clone();
        let signature = self.snapshot.signature(target).unwrap();
        let Some(selector) = self.selector.clone() else {
            return Err(vec![Diagnostic::error(
                "generate.util-selector",
                &origin.file,
                origin.range,
                "A util call requires a selector",
            )]);
        };
        let owners = if as_injection {
            Vec::new()
        } else {
            composition_classes(&selector)
        };
        let arguments: Vec<_> = signature
            .parameters
            .iter()
            .map(|p| canonical(&call_frame.parameters[&p.symbol].text))
            .collect();
        let symbol = self.snapshot.symbol(target).unwrap();
        let context = if self.unlayered || self.entry.is_global() {
            "unlayered".to_owned()
        } else {
            format!("layer-{}", self.cascade_level)
        };
        let identity = format!("{context}:{}:{}:{:?}", def_file.0, symbol.name, arguments);
        let mut label = std::iter::once(readable(&symbol.name))
            .chain(arguments.iter().map(|v| readable(v)))
            .collect::<Vec<_>>()
            .join("_");
        let base = format!("_util_{label}");
        if !owners.is_empty() {
            label.push('_');
            label.extend(identity.bytes().map(|byte| format!("{byte:02x}")));
        }
        let class = format!("_util_{label}");
        self.utility_names
            .insert(class.clone(), (base, identity.clone()));
        let old_output = call_output;
        if !owners.is_empty() {
            self.output_identity = self.utility_output_identity;
        }
        self.util_depth += 1;
        let expanded = self.nodes(&def_file, &body.children, call_frame, depth + 1);
        self.util_depth -= 1;
        self.output_identity = old_output;
        let expanded = expanded?;
        let mut css = Mapped::default();
        let header = if owners.is_empty() {
            format!("_util_inj_\\[{label}\\], {selector}")
        } else {
            format!(":global(.{class})")
        };
        let mut mapped_header = Mapped::default();
        mapped_header.push(&header, origin);
        let rule = Statement {
            unlayered: self.unlayered,
            kind: NodeKind::Rule,
            header: mapped_header,
            children: Some(expanded),
            origin: origin.clone(),
            preserve_content: false,
        };
        for statement in self.flatten(vec![rule], None, 0)? {
            let layered = !statement.unlayered && context != "unlayered";
            if layered {
                css.push(&format!("@layer {context} {{ @layer utils {{\n"), origin);
            }
            for (condition, location) in &self.conditions {
                css.append(condition);
                css.push(" {\n", location);
            }
            self.print(&statement, &mut css);
            for (_, location) in self.conditions.iter().rev() {
                css.push("}\n", location);
            }
            if layered {
                css.push("}}\n", origin);
            }
        }
        if owners.is_empty() {
            self.injected_utils.append(&css);
        } else {
            for owner in owners {
                self.utility_classes
                    .entry(owner)
                    .or_default()
                    .push(class.clone());
            }
            let key = format!(
                "{identity}:{:?}",
                self.conditions
                    .iter()
                    .map(|(m, _)| &m.text)
                    .collect::<Vec<_>>()
            );
            if !self.utilities.contains_key(&key) {
                self.utility_order.push(key.clone());
                self.utilities.insert(key, css);
            }
        }
        Ok(())
    }

    fn print(&self, statement: &Statement, out: &mut Mapped) {
        out.append(&statement.header);
        if let Some(children) = &statement.children {
            out.push(" {\n", &statement.origin);
            for child in children {
                if child.preserve_content {
                    continue;
                }
                self.print(child, out);
            }
            out.push("}\n", &statement.origin);
        } else {
            out.push(";\n", &statement.origin);
        }
    }
}
pub(super) fn global_keyframe(name: &str) -> String {
    format!(
        "__xcss_global_{}",
        scoped_property(&FileId("keyframes".into()), name).replace('-', "_")
    )
}
fn native_import_string<'a>(parse: &'a ParseResult, node: &Node) -> Option<&'a xcss_syntax::Token> {
    parse
        .tokens
        .iter()
        .filter(|t| {
            node.header.contains(t.range.start)
                && !matches!(
                    t.kind,
                    xcss_syntax::TokenKind::Whitespace | xcss_syntax::TokenKind::Comment
                )
        })
        .nth(2)
        .filter(|t| t.kind == xcss_syntax::TokenKind::String)
}

fn parsed_text(text: &str) -> ParseResult {
    xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
        FileId("utility".into()),
        0,
        text.to_owned(),
    )))
}
fn canonical(text: &str) -> String {
    let parse = parsed_text(text);
    parse
        .tokens
        .iter()
        .filter(|t| {
            !matches!(
                t.kind,
                xcss_syntax::TokenKind::Whitespace | xcss_syntax::TokenKind::Comment
            )
        })
        .map(|t| parse.token_text(t))
        .collect::<Vec<_>>()
        .join(" ")
}
fn readable(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
fn composition_classes(selector: &str) -> Vec<String> {
    let members = xcss_syntax::analyze_selectors(selector, 0, None);
    let mut classes = Vec::new();
    for member in members {
        let mut text = selector[member.range.start..member.range.end].trim();
        if let Some(local) = text
            .strip_prefix(":local(")
            .and_then(|s| s.strip_suffix(')'))
        {
            text = local.trim();
        }
        let parse = parsed_text(text);
        let tokens: Vec<_> = parse
            .tokens
            .iter()
            .filter(|t| {
                !matches!(
                    t.kind,
                    xcss_syntax::TokenKind::Whitespace | xcss_syntax::TokenKind::Comment
                )
            })
            .collect();
        if tokens.len() != 2
            || parse.token_text(tokens[0]) != "."
            || tokens[1].kind != xcss_syntax::TokenKind::Word
        {
            return Vec::new();
        }
        classes.push(xcss_syntax::ast::decode_identifier(
            parse.token_text(tokens[1]),
        ));
    }
    classes
}
fn normalize_selector(raw: &str) -> String {
    // Scope switches only occur outside strings and attribute selectors; parse token ranges.
    let parse = xcss_syntax::parse(std::sync::Arc::new(xcss_source::SourceFile::new(
        FileId("selector".into()),
        0,
        format!("{raw} {{}}"),
    )));
    let range = TextRange::new(0, raw.len());
    let tokens: Vec<_> = parse
        .tokens
        .iter()
        .filter(|t| {
            t.range.end <= range.end
                && !matches!(
                    t.kind,
                    xcss_syntax::TokenKind::Whitespace | xcss_syntax::TokenKind::Comment
                )
        })
        .collect();
    let mut out = String::new();
    let mut cursor = 0;
    let mut depth = 0usize;
    let mut open = false;
    for (i, token) in tokens.iter().enumerate() {
        let text = parse.token_text(token);
        if text == ":"
            && depth == 0
            && tokens
                .get(i + 1)
                .is_some_and(|t| matches!(parse.token_text(t), "global" | "local"))
            && tokens.get(i + 2).is_none_or(|t| parse.token_text(t) != "(")
        {
            if token.range.start < cursor {
                continue;
            }
            out.push_str(&raw[cursor..token.range.start]);
            if open {
                out.push(')');
                out.push(' ');
            }
            out.push(':');
            out.push_str(parse.token_text(tokens[i + 1]));
            out.push('(');
            cursor = tokens[i + 1].range.end;
            while cursor < raw.len() && raw[cursor..].starts_with(char::is_whitespace) {
                cursor += raw[cursor..].chars().next().unwrap().len_utf8();
            }
            open = true;
        } else if text == "," && depth == 0 && open {
            out.push_str(raw[cursor..token.range.start].trim_end());
            out.push(')');
            cursor = token.range.start;
            open = false;
        }
        match text {
            "(" | "[" => depth += 1,
            ")" | "]" => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    out.push_str(raw[cursor..].trim_end());
    if open {
        out.push(')');
    }
    out
}

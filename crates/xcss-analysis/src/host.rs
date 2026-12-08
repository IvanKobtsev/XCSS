use super::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateError {
    StaleRevision,
    InvalidModuleId,
}

#[derive(Default)]
pub struct AnalysisHost {
    files: BTreeMap<FileId, Arc<ParseResult>>,
    revisions: BTreeMap<FileId, u64>,
    resolutions: BTreeMap<(FileId, String), Option<FileId>>,
    generation: u64,
    cached: Option<AnalysisSnapshot>,
    suffix_length: Option<usize>,
    naming_conventions: NamingConventions,
    external_variants: VariantResolutions,
}
impl AnalysisHost {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn set_naming_conventions(&mut self, conventions: NamingConventions) {
        if self.naming_conventions != conventions {
            self.naming_conventions = conventions;
            self.changed();
        }
    }
    pub fn set_suffix_length(&mut self, length: usize) -> Result<(), String> {
        if !(1..=16).contains(&length) {
            return Err("suffixLength must be an integer from 1 through 16".into());
        }
        if self.suffix_length != Some(length) {
            self.suffix_length = Some(length);
            self.changed();
        }
        Ok(())
    }
    pub fn set_file(
        &mut self,
        id: FileId,
        revision: u64,
        text: impl Into<Arc<str>>,
    ) -> Result<(), UpdateError> {
        if id.0.is_empty() || id.0.contains('\\') {
            return Err(UpdateError::InvalidModuleId);
        }
        if self.revisions.get(&id).is_some_and(|&old| revision <= old) {
            return Err(UpdateError::StaleRevision);
        }
        let parsed = Arc::new(xcss_syntax::parse(Arc::new(SourceFile::new(
            id.clone(),
            revision,
            text,
        ))));
        self.files.insert(id.clone(), parsed);
        self.revisions.insert(id, revision);
        self.changed();
        Ok(())
    }
    pub fn remove_file(&mut self, id: &FileId, revision: u64) -> Result<(), UpdateError> {
        if self.revisions.get(id).is_some_and(|&old| revision <= old) {
            return Err(UpdateError::StaleRevision);
        }
        self.files.remove(id);
        self.revisions.insert(id.clone(), revision);
        self.resolutions.retain(|(file, _), _| file != id);
        self.changed();
        Ok(())
    }
    pub fn set_resolution(
        &mut self,
        importer: FileId,
        specifier: impl Into<String>,
        target: Option<FileId>,
    ) {
        self.resolutions
            .insert((importer, specifier.into()), target);
        self.changed();
    }
    /// Atomically replace host-resolved TypeScript variant contracts.
    pub fn set_variant_resolutions(&mut self, resolutions: VariantResolutions) {
        if self.external_variants != resolutions {
            self.external_variants = resolutions;
            self.changed();
        }
    }
    fn changed(&mut self) {
        self.generation += 1;
        self.cached = None;
    }
    pub fn snapshot(&mut self) -> AnalysisSnapshot {
        if let Some(snapshot) = &self.cached {
            return snapshot.clone();
        }
        let snapshot = AnalysisSnapshot(Arc::new(analyze(
            self.generation,
            self.files.clone(),
            &self.resolutions,
            self.suffix_length.unwrap_or(3),
            self.naming_conventions,
            &self.external_variants,
        )));
        self.cached = Some(snapshot.clone());
        snapshot
    }
}

#[derive(Clone)]
pub struct AnalysisSnapshot(Arc<Database>);
impl AnalysisSnapshot {
    pub fn naming_conventions(&self) -> NamingConventions {
        self.0.naming_conventions
    }
    pub fn variant_requests(&self) -> Vec<VariantRequest> {
        variants::requests(&self.0)
    }
    pub fn variant_resolution(&self, request: &VariantRequest) -> Option<&ExternalVariants> {
        self.0
            .external_variants
            .get(&(request.location.file.clone(), request.location.range.start))
    }
    pub fn variant_dependencies(&self, file: &FileId) -> BTreeSet<FileId> {
        self.0
            .external_variants
            .iter()
            .filter(|((owner, _), _)| owner == file)
            .flat_map(|(_, resolution)| resolution.dependencies.iter().cloned())
            .collect()
    }
    /// Standalone ignore comments suppress warnings on the next physical line.
    pub fn warning_suppressed(&self, diagnostic: &Diagnostic) -> bool {
        let Some(parse) = self.syntax(&diagnostic.location.file) else {
            return false;
        };
        let Some(at) = parse.source.byte_to_utf16(diagnostic.location.range.start) else {
            return false;
        };
        parse
            .tokens
            .iter()
            .filter(|t| t.kind == TokenKind::Comment)
            .any(|token| {
                let Some(comment) = parse.slice(token.range).strip_prefix("//") else {
                    return false;
                };
                let Some(list) = comment.trim_start().strip_prefix("@xcss-ignore") else {
                    return false;
                };
                list.starts_with(char::is_whitespace)
                    && parse.source.text()[..token.range.start]
                        .rsplit('\n')
                        .next()
                        .is_some_and(|line| line.trim().is_empty())
                    && parse
                        .source
                        .byte_to_utf16(token.range.start)
                        .is_some_and(|p| p.line + 1 == at.line)
                    && list
                        .split(',')
                        .any(|code| code.trim().eq_ignore_ascii_case(diagnostic.code))
            })
    }
    /// Advisory availability diagnostics using statically recognized importing-file injections.
    pub fn variable_diagnostics(&self, injected: &BTreeSet<(FileId, String)>) -> Vec<Diagnostic> {
        let mut diagnostics = vec![];
        for (file, interface) in &self.0.interfaces {
            for variable in interface.variables.values().filter(|v| {
                !v.declared && !injected.contains(&(file.clone(), v.scoped_name.clone()))
            }) {
                for location in &variable.uses {
                    let mut diagnostic = Diagnostic::error(
                        "XC-506",
                        file,
                        location.range,
                        format!(
                            "Variable {} is not declared in this module or a global :root, and is not injected through xVars by an importer.",
                            variable.scoped_name
                        ),
                    );
                    diagnostic.severity = xcss_source::Severity::Warning;
                    if !self.warning_suppressed(&diagnostic) {
                        diagnostics.push(diagnostic);
                    }
                }
            }
        }
        diagnostics
    }
    pub fn global_files(&self) -> impl Iterator<Item = &FileId> {
        self.files().filter(|file| file.is_global())
    }
    pub fn suffix_length(&self) -> usize {
        self.0.names.length
    }
    pub fn scoped_name(&self, namespace: &str, file: &FileId, name: &str) -> String {
        self.0
            .names
            .get(namespace, name, &file.0)
            .unwrap_or(name)
            .to_owned()
    }

    pub fn module_interface(&self, file: &FileId) -> Option<&ModuleInterface> {
        self.0.interfaces.get(file)
    }
    pub fn resolved_module(&self, file: &FileId, specifier: &str) -> Option<&FileId> {
        self.0
            .resolutions
            .get(&(file.clone(), specifier.to_owned()))?
            .as_ref()
    }
    /// Infer an original-source subexpression using this snapshot's resolved symbols.
    pub fn value_type(&self, file: &FileId, value: &Value) -> ValueType {
        if self.0.files.contains_key(file) {
            expression_type(&self.0, file, value)
        } else {
            ValueType::Unknown
        }
    }
    pub fn constant_initializer(&self, id: SymbolId) -> Option<(&ParseResult, Value)> {
        let symbol = self.symbol(id)?;
        if symbol.kind != SymbolKind::Constant {
            return None;
        }
        let parse = self.syntax(&symbol.location.file)?;
        Some((parse, self.0.constants.get(&id)?.clone()))
    }
    pub fn imports(&self) -> &[ImportBinding] {
        &self.0.imports
    }
    pub fn variable_registration(&self, id: SymbolId) -> Option<VariableRegistration> {
        let symbol = self.symbol(id)?;
        if symbol.kind != SymbolKind::Variable {
            return None;
        }
        let parsed = self.syntax(&symbol.location.file)?;
        let syntax = parsed.tree.descendants().find_map(|n| {
            parsed
                .variable(n)
                .filter(|v| v.range == symbol.location.range)
        })?;
        Some(VariableRegistration {
            symbol: id,
            location: symbol.location.clone(),
            value_type: symbol.value_type.clone(),
            initial: syntax.initial.map(str::to_owned),
            inherits: syntax.inherits,
        })
    }
    pub fn files(&self) -> impl Iterator<Item = &FileId> {
        self.0.files.keys()
    }
    pub fn resolved_call(&self, file: &FileId, node: &Node) -> Option<SymbolId> {
        let syntax = self.syntax(file)?.call(node)?;
        self.0
            .references
            .iter()
            .find(|r| r.location.file == *file && r.location.range == syntax.name_range)
            .and_then(|r| r.target)
    }
    pub fn injection_definition(&self, id: SymbolId) -> Option<(&ParseResult, &Node)> {
        let symbol = self.symbol(id)?;
        if !matches!(symbol.kind, SymbolKind::Injection | SymbolKind::Util) {
            return None;
        }
        let parse = self.syntax(&symbol.location.file)?;
        let node = parse.tree.descendants().find(|n| {
            parse
                .injection(n)
                .is_some_and(|i| i.name_range == symbol.location.range)
        })?;
        Some((parse, node))
    }
    pub fn function_definition(&self, id: SymbolId) -> Option<(&ParseResult, &Node)> {
        let symbol = self.symbol(id)?;
        if symbol.kind != SymbolKind::Function {
            return None;
        }
        let parse = self.syntax(&symbol.location.file)?;
        let node = parse.tree.descendants().find(|n| {
            parse
                .function(n)
                .is_some_and(|f| f.signature.name_range == symbol.location.range)
        })?;
        Some((parse, node))
    }
    pub fn function_signature(&self, id: SymbolId) -> Option<FunctionSignature> {
        let symbol = self.symbol(id)?;
        if symbol.kind != SymbolKind::Function {
            return None;
        }
        Some(FunctionSignature {
            symbol: id,
            parameters: self.signature(id)?.parameters.clone(),
            return_type: symbol.value_type.clone(),
        })
    }
    /// Function names visible through local definitions, imports, or unique global lookup.
    pub fn visible_functions(&self, file: &FileId) -> Vec<(String, SymbolId)> {
        self.visible_callables(file)
            .into_iter()
            .filter(|(_, id)| {
                self.symbol(*id)
                    .is_some_and(|s| s.kind == SymbolKind::Function)
            })
            .collect()
    }
    /// Authored CSS variable names visible in this module. Ignore a reference
    /// being edited unless the name is also declared or used elsewhere.
    pub fn visible_variables(&self, file: &FileId, editing: TextRange) -> Vec<String> {
        let mut names = self.0.global_variables.clone();
        if let Some(interface) = self.module_interface(file) {
            for variable in interface.variables.values() {
                if !variable.declared
                    && !variable
                        .uses
                        .iter()
                        .any(|location| location.range != editing)
                {
                    continue;
                }
                if let Some(parse) = self.syntax(file) {
                    names.insert(decode_identifier(parse.slice(variable.location.range)));
                }
            }
        }
        names.into_iter().filter(|name| name.len() > 2).collect()
    }

    /// Expected CSS type at a completion slot, or unknown for ambiguous contexts.
    pub fn expected_property_type(&self, file: &FileId, editing: TextRange) -> ValueType {
        self.syntax(file).map_or(ValueType::Unknown, |parse| {
            completion::expected(parse, editing)
        })
    }

    /// Visible authored names and types, excluding the edited use from inference.
    pub fn visible_variables_with_types(
        &self,
        file: &FileId,
        editing: TextRange,
    ) -> Vec<(String, ValueType)> {
        let names = self.visible_variables(file, editing);
        let mut types = completion::global_types(&self.0);
        if let Some(interface) = self.module_interface(file)
            && let Some(parse) = self.syntax(file)
        {
            for variable in interface.variables.values() {
                types.insert(
                    decode_identifier(parse.slice(variable.location.range)),
                    completion::variable_type(&self.0, file, variable, editing),
                );
            }
        }
        names
            .into_iter()
            .map(|name| {
                let ty = types.remove(&name).unwrap_or(ValueType::Unknown);
                (name, ty)
            })
            .collect()
    }

    /// Constants and parameters visible at a reference using lexical binding rules.
    /// Defaults may use earlier parameters, but not themselves or later parameters.
    pub fn visible_lexical_symbols(
        &self,
        file: &FileId,
        range: TextRange,
    ) -> Vec<(String, SymbolId)> {
        if self
            .syntax(file)
            .is_some_and(|parse| is_transition_property_name(parse, range))
        {
            return Vec::new();
        }
        let Some(scope) = self.0.scope_at(file, range) else {
            return Vec::new();
        };
        let default_parameter = self.syntax(file).and_then(|parse| {
            parse
                .tree
                .descendants()
                .filter_map(|node| parse.injection(node))
                .flat_map(|callable| callable.parameters)
                .find(|parameter| {
                    parameter.default.is_some_and(|text| {
                        let start = text.as_ptr() as usize - parse.source.text().as_ptr() as usize;
                        start <= range.start && range.end <= start + text.len()
                    })
                })
                .map(|parameter| parameter.range.start)
        });
        let mut names = BTreeMap::new();
        for symbol in self
            .symbols()
            .iter()
            .filter(|symbol| matches!(symbol.kind, SymbolKind::Constant | SymbolKind::Parameter))
        {
            if let Some(id) = self.0.constant_at(file, scope, &symbol.name, range.start).0 {
                let resolved = &self.0.symbols[id.0];
                if resolved.kind == SymbolKind::Parameter
                    && default_parameter.is_some_and(|start| resolved.location.range.start >= start)
                {
                    continue;
                }
                names.insert(resolved.name.clone(), id);
            }
        }
        for import in self.imports().iter().filter(|i| i.location.file == *file) {
            if let Some(namespace) = import
                .symbol
                .and_then(|id| self.symbol(id))
                .filter(|s| s.kind == SymbolKind::Namespace)
            {
                for symbol in self.symbols().iter().filter(|s| {
                    s.kind == SymbolKind::Constant
                        && Some(&s.location.file) == import.target_file.as_ref()
                        && self.0.scopes[s.scope.0].parent.is_none()
                }) {
                    names.insert(format!("{}.{}", namespace.name, symbol.name), symbol.id);
                }
            }
        }
        names.into_iter().collect()
    }

    /// Callable names using the same precedence as call resolution.
    pub fn visible_callables(&self, file: &FileId) -> Vec<(String, SymbolId)> {
        let mut names = BTreeMap::new();
        for symbol in self.symbols().iter().filter(|s| {
            matches!(
                s.kind,
                SymbolKind::Function | SymbolKind::Injection | SymbolKind::Util
            )
        }) {
            let imported = self.imports().iter().find(|i| {
                i.location.file == *file
                    && !i
                        .symbol
                        .and_then(|id| self.symbol(id))
                        .is_some_and(|s| s.kind == SymbolKind::Namespace)
                    && self.syntax(file).is_some_and(|p| {
                        decode_identifier(p.slice(i.location.range)) == symbol.name
                    })
            });
            let candidates: Vec<_> = self
                .symbols()
                .iter()
                .filter(|s| {
                    matches!(
                        s.kind,
                        SymbolKind::Injection | SymbolKind::Util | SymbolKind::Function
                    ) && s.name == symbol.name
                        && s.location.file.is_global()
                })
                .collect();
            let target = self
                .0
                .callable(file, &symbol.name)
                .or_else(|| imported.and_then(|i| i.symbol))
                .or_else(|| {
                    if imported.is_none() && candidates.len() == 1 {
                        Some(candidates[0].id)
                    } else {
                        None
                    }
                });
            if target == Some(symbol.id) {
                names.insert(symbol.name.clone(), symbol.id);
            }
        }
        for import in self.imports().iter().filter(|i| i.location.file == *file) {
            if let Some(namespace) = import
                .symbol
                .and_then(|id| self.symbol(id))
                .filter(|s| s.kind == SymbolKind::Namespace)
            {
                for symbol in self.symbols().iter().filter(|s| {
                    matches!(
                        s.kind,
                        SymbolKind::Function | SymbolKind::Injection | SymbolKind::Util
                    ) && Some(&s.location.file) == import.target_file.as_ref()
                }) {
                    names.insert(format!("{}.{}", namespace.name, symbol.name), symbol.id);
                }
            }
        }
        names.into_iter().collect()
    }
    pub fn resolved_value_call(&self, file: &FileId, value: &Value) -> Option<SymbolId> {
        let ValueKind::Call { name_range, .. } = &value.kind else {
            return None;
        };
        self.0
            .references
            .iter()
            .find(|r| r.location.file == *file && r.location.range == *name_range)
            .and_then(|r| r.target)
    }
    pub fn revision(&self) -> u64 {
        self.0.generation
    }
    pub fn syntax(&self, file: &FileId) -> Option<&ParseResult> {
        self.0.files.get(file).map(Arc::as_ref)
    }
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.0.diagnostics
    }
    pub fn symbols(&self) -> &[Symbol] {
        &self.0.symbols
    }
    pub fn scopes(&self) -> &[Scope] {
        &self.0.scopes
    }
    pub fn references(&self) -> &[Reference] {
        &self.0.references
    }
    pub fn dependencies(&self) -> &[Dependency] {
        &self.0.dependencies
    }
    pub fn expressions(&self) -> &[Expression] {
        &self.0.expressions
    }
    pub fn symbol(&self, id: SymbolId) -> Option<&Symbol> {
        self.0.symbols.get(id.0)
    }
    pub fn symbol_at(&self, file: &FileId, offset: usize) -> Option<&Symbol> {
        self.0
            .symbols
            .iter()
            .find(|s| &s.location.file == file && s.location.range.contains(offset))
            .or_else(|| {
                self.0
                    .references
                    .iter()
                    .filter(|r| &r.location.file == file && r.location.range.contains(offset))
                    .min_by_key(|r| r.location.range.end - r.location.range.start)
                    .and_then(|r| r.target)
                    .and_then(|id| self.symbol(id))
            })
    }
    pub fn references_to(&self, id: SymbolId) -> impl Iterator<Item = &Reference> {
        self.0
            .references
            .iter()
            .filter(move |r| r.target == Some(id))
    }
    pub fn signature(&self, id: SymbolId) -> Option<&InjectionSignature> {
        self.0.signatures.get(&id)
    }
    pub fn variable_at(
        &self,
        file: &FileId,
        offset: usize,
    ) -> Option<(&VariableContract, &Location)> {
        self.module_interface(file)?
            .variables
            .values()
            .find_map(|v| {
                v.declarations
                    .iter()
                    .chain(&v.uses)
                    .find(|l| l.range.contains(offset))
                    .map(|l| (v, l))
            })
    }
    pub fn type_at(&self, file: &FileId, offset: usize) -> Option<&ValueType> {
        if let Some((variable, _)) = self.variable_at(file, offset) {
            return Some(&variable.value_type);
        }
        self.symbol_at(file, offset)
            .map(|s| &s.value_type)
            .or_else(|| {
                self.0
                    .expressions
                    .iter()
                    .find(|e| &e.location.file == file && e.location.range.contains(offset))
                    .map(|e| &e.value_type)
            })
    }
}

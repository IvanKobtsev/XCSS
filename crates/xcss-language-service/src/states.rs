use super::*;
use xcss_typescript::{ClassUsagePlan, StateDefinition};

impl ServiceSnapshot {
    fn state_plan(&self) -> Option<&ClassUsagePlan> {
        self.4
            .get_or_init(|| {
                let Some(config) = &self.1.config else {
                    return Ok(ClassUsagePlan::default());
                };
                xcss_typescript::class_usage(
                    &TypeScriptProject {
                        config: config.clone(),
                        files: self.1.files.clone(),
                    },
                    &self.0,
                )
            })
            .as_ref()
            .ok()
    }

    pub(super) fn state_at(
        &self,
        file: &FileId,
        offset: usize,
    ) -> Option<(FileId, String, Location, &StateDefinition)> {
        let plan = self.state_plan()?;
        if let Some(parse) = self.0.syntax(file) {
            for node in parse.tree.descendants() {
                for state in parse.states(node) {
                    if state.range.contains(offset) {
                        return Some((
                            file.clone(),
                            state.name.clone(),
                            Location {
                                file: file.clone(),
                                range: state.range,
                            },
                            plan.states.get(file)?.get(&state.name)?,
                        ));
                    }
                }
            }
        } else {
            for (module, states) in &plan.states {
                for (label, state) in states {
                    if let Some(location) = state
                        .locations
                        .iter()
                        .find(|l| l.file == *file && l.range.contains(offset))
                    {
                        return Some((module.clone(), label.clone(), location.clone(), state));
                    }
                }
            }
        }
        None
    }

    pub(super) fn state_definitions(
        &self,
        file: &FileId,
        offset: usize,
    ) -> Option<Vec<EditorLocation>> {
        let (_, _, _, state) = self.state_at(file, offset)?;
        Some(
            state
                .locations
                .iter()
                .filter_map(|l| self.location(l))
                .collect(),
        )
    }

    pub(super) fn state_references(
        &self,
        file: &FileId,
        offset: usize,
        include_declaration: bool,
    ) -> Option<Vec<EditorLocation>> {
        let (module, label, _, state) = self.state_at(file, offset)?;
        // A TS key supplies all of its union alternatives.
        let labels: Vec<_> = if self.0.syntax(file).is_none() {
            self.state_plan()?
                .states
                .get(&module)?
                .iter()
                .filter(|(_, s)| s.key == state.key)
                .map(|(l, _)| l.clone())
                .collect()
        } else {
            vec![label]
        };
        let parse = self.0.syntax(&module)?;
        let mut locations = Vec::new();
        if include_declaration {
            locations.extend(state.locations.iter().filter_map(|l| self.location(l)));
        }
        for node in parse.tree.descendants() {
            for state in parse.states(node) {
                if labels.contains(&state.name) {
                    locations.extend(self.location(&Location {
                        file: module.clone(),
                        range: state.range,
                    }));
                }
            }
        }
        Some(locations)
    }

    pub(super) fn state_completion(&self, file: &FileId, offset: usize) -> Option<Vec<Completion>> {
        let parse = self.0.syntax(file)?;
        let source = parse.source.text();
        let prefix = &source[..offset];
        let start = prefix.rfind("$:")? + 2;
        if !prefix[start..]
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '\\'))
        {
            return None;
        }
        let mut end = offset;
        while let Some(c) = source[end..]
            .chars()
            .next()
            .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        {
            end += c.len_utf8();
        }
        // Do not offer states inside declarations, strings, or comments.
        if parse.tokens.iter().any(|t| {
            t.range.contains(start.saturating_sub(2))
                && matches!(t.kind, TokenKind::String | TokenKind::Comment)
        }) {
            return None;
        }
        if !parse.tree.descendants().any(|n| {
            (n.kind == NodeKind::Rule || parse.slice(n.header).trim_start().starts_with("$:"))
                && n.header.start <= start
                && start <= n.header.end
        }) {
            return None;
        }
        let range = self
            .location(&Location {
                file: file.clone(),
                range: TextRange::new(start, end),
            })?
            .range;
        let states = self.state_plan()?.states.get(file)?;
        Some(
            states
                .keys()
                .map(|name| Completion {
                    label: name.clone(),
                    kind: "property",
                    range: range.clone(),
                    new_text: xcss_source::escape_identifier(name),
                })
                .collect(),
        )
    }
}

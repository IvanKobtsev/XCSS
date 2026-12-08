/// Authored identifier conventions. CamelCase also permits PascalCase.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum NamingConvention {
    #[default]
    CamelCase,
    KebabCase,
}

impl NamingConvention {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "camelCase" => Ok(Self::CamelCase),
            "kebab-case" => Ok(Self::KebabCase),
            _ => Err("must be \"camelCase\" or \"kebab-case\"".into()),
        }
    }

    pub fn accepts(self, name: &str) -> bool {
        match self {
            Self::CamelCase => {
                name.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
                    && name.bytes().all(|c| c.is_ascii_alphanumeric())
            }
            Self::KebabCase => {
                name.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    && name.split('-').all(|part| {
                        !part.is_empty()
                            && part
                                .bytes()
                                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                    })
            }
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::CamelCase => "camelCase or PascalCase",
            Self::KebabCase => "kebab-case",
        }
    }

    pub fn state_key(self, key: &str) -> String {
        match self {
            Self::CamelCase => key.to_owned(),
            Self::KebabCase => crate::state_key(key),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NamingConventions {
    pub constants: NamingConvention,
    pub classes: NamingConvention,
    pub states: NamingConvention,
    pub variant_groups: NamingConvention,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authored_names() {
        for name in ["a", "buttonRoot", "ButtonRoot", "HTTP2", "button2"] {
            assert!(NamingConvention::CamelCase.accepts(name), "{name}");
        }
        for name in ["a", "button-root", "button2", "button-2"] {
            assert!(NamingConvention::KebabCase.accepts(name), "{name}");
        }
        for name in ["", "2button", "button_root", "é", "-button", "button-"] {
            assert!(!NamingConvention::CamelCase.accepts(name), "{name}");
            assert!(!NamingConvention::KebabCase.accepts(name), "{name}");
        }
        assert!(!NamingConvention::CamelCase.accepts("button-root"));
        for name in ["Button", "buttonRoot", "button--root"] {
            assert!(!NamingConvention::KebabCase.accepts(name));
        }
        assert_eq!(
            NamingConvention::CamelCase.state_key("IsSelected"),
            "IsSelected"
        );
        assert_eq!(
            NamingConvention::KebabCase.state_key("isSelected"),
            "is-selected"
        );
    }
}

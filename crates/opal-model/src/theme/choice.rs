//! Which theme applies to what is shown.
//!
//! One rule, highest first, at the computer's theme level
//! ([`ThemeLevel`]; item level unless the operator chose another):
//!
//! - **Songs, slides and everything else:** the service entry's own theme
//!   (chosen for that entry in the service), then the item's own theme
//!   (`theme.ref`), then the service's theme, then the library's default
//!   theme, then Opal's built-in theme.
//! - **Bible passages:** the entry's own theme, then the passage's own
//!   theme, then the service's Bible theme, then the library's Bible
//!   theme, then the service's theme, then the library's default theme,
//!   then Opal's built-in theme. So scripture gets its own layout wherever
//!   one is set, and otherwise looks like the rest of the service.
//!
//! The theme level leaves themes out of the rule: at service level the
//! item's own theme; at global level the item's own theme and both of
//! the service's themes. An entry's own theme (a deliberate choice for
//! one entry) and the library's Bible theme (for passages) apply at every
//! level.
//!
//! A theme the library does not have (deleted, or not imported yet) is
//! skipped, and the next one in the rule is used. An output with a theme of
//! its own (a stage display) uses it whatever the rule says.
//!
//! The library's defaults are in its manifest (`themes`); the service's
//! come with services (M4).

use serde::{Deserialize, Serialize};

use crate::Extra;
use crate::ids::ItemId;

/// Which rule picked a theme: shown in the service's details
/// (“Shows with Opal Dark (service)”).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ThemeSource {
    /// Opal's built-in theme: nothing else was set.
    Builtin,
    /// The library's default theme.
    Default,
    /// The library's Bible theme.
    DefaultBible,
    /// The service's theme.
    Service,
    /// The service's Bible theme.
    ServiceBible,
    /// The item's own theme.
    Item,
    /// The service entry's own theme, chosen for that entry in the
    /// service.
    Entry,
    /// The output's own theme (a stage display).
    Output,
    /// Given directly rather than by the rule (the theme editor editing a
    /// theme).
    Direct,
}

impl ThemeSource {
    /// Every source, for parsing.
    pub const ALL: [Self; 9] = [
        Self::Builtin,
        Self::Default,
        Self::DefaultBible,
        Self::Service,
        Self::ServiceBible,
        Self::Item,
        Self::Entry,
        Self::Output,
        Self::Direct,
    ];

    /// Its name in the command bus (`library.theme_for`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Builtin => "builtin",
            Self::Default => "default",
            Self::DefaultBible => "bible",
            Self::Service => "service",
            Self::ServiceBible => "service_bible",
            Self::Item => "item",
            Self::Entry => "entry",
            Self::Output => "output",
            Self::Direct => "direct",
        }
    }

    /// The source named `name`, as [`Self::as_str`] writes it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == name)
    }
}

/// Whose theme wins: a per-computer setting (`settings.set_theme_level`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum ThemeLevel {
    /// Each item's own theme wins, then the service's, then the default.
    #[default]
    Item,
    /// The service's theme wins over items' own themes.
    Service,
    /// The library's default theme wins over services' and items' own
    /// themes.
    Global,
}

impl ThemeLevel {
    /// Every level, in the order the settings offer them.
    pub const ALL: [Self; 3] = [Self::Item, Self::Service, Self::Global];

    /// Its name in the command bus.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Item => "item",
            Self::Service => "service",
            Self::Global => "global",
        }
    }

    /// The level named `name`, as [`Self::as_str`] writes it.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.as_str() == name)
    }

    /// Whether this level is why `source` was picked: the service's or the
    /// default theme standing in for themes the level leaves out.
    #[must_use]
    pub const fn decided(self, source: ThemeSource) -> bool {
        matches!(
            (self, source),
            (
                Self::Service | Self::Global,
                ThemeSource::Default | ThemeSource::Service
            )
        )
    }
}

/// The themes a library uses when nothing more particular is set
/// (`themes` in the library manifest).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LibraryThemes {
    /// The theme for everything without one of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<ItemId>,
    /// The theme for Bible passages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bible: Option<ItemId>,
    /// Fields this version of Opal does not know, kept as they are.
    #[serde(flatten)]
    pub extra: Extra,
}

impl LibraryThemes {
    /// Whether neither is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// The themes that could apply, from the lowest level to the highest.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThemeRule {
    /// The library's default theme.
    pub default: Option<ItemId>,
    /// The library's Bible theme.
    pub default_bible: Option<ItemId>,
    /// The service's theme.
    pub service: Option<ItemId>,
    /// The service's Bible theme.
    pub service_bible: Option<ItemId>,
    /// The service entry's own theme, when shown from a service.
    pub entry: Option<ItemId>,
    /// Whose theme wins.
    pub level: ThemeLevel,
}

impl ThemeRule {
    /// The rule with the library's themes and no service, at item level.
    #[must_use]
    pub const fn library(themes: &LibraryThemes) -> Self {
        Self {
            default: themes.default,
            default_bible: themes.bible,
            service: None,
            service_bible: None,
            entry: None,
            level: ThemeLevel::Item,
        }
    }

    /// The candidates in order, highest first.
    fn candidates(&self, item: Option<ItemId>, scripture: bool) -> Vec<(ThemeSource, ItemId)> {
        let own = self.level == ThemeLevel::Item;
        let service = self.level != ThemeLevel::Global;
        let mut ordered = vec![(ThemeSource::Entry, self.entry)];
        if own {
            ordered.push((ThemeSource::Item, item));
        }
        if scripture {
            if service {
                ordered.push((ThemeSource::ServiceBible, self.service_bible));
            }
            ordered.push((ThemeSource::DefaultBible, self.default_bible));
        }
        if service {
            ordered.push((ThemeSource::Service, self.service));
        }
        ordered.push((ThemeSource::Default, self.default));
        ordered
            .into_iter()
            .filter_map(|(source, id)| Some((source, id?)))
            .collect()
    }

    /// The theme for something whose own theme is `item`; `scripture`
    /// for Bible passages. `exists` says whether the library has a theme;
    /// ones it does not are skipped and listed in
    /// [`ThemeChoice::missing`].
    #[must_use]
    pub fn choose(
        &self,
        item: Option<ItemId>,
        scripture: bool,
        exists: impl Fn(&ItemId) -> bool,
    ) -> ThemeChoice {
        let mut missing = Vec::new();
        for (source, id) in self.candidates(item, scripture) {
            if exists(&id) {
                return ThemeChoice {
                    theme: Some(id),
                    source,
                    missing,
                };
            }
            missing.push((source, id));
        }
        ThemeChoice {
            theme: None,
            source: ThemeSource::Builtin,
            missing,
        }
    }
}

/// The theme the rule picked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    /// The theme item to use; `None` for Opal's built-in theme
    /// ([`super::ThemeContent::basic`]).
    pub theme: Option<ItemId>,
    /// Which rule picked it.
    pub source: ThemeSource,
    /// Themes higher in the rule that the library does not have, so the
    /// interface can say why they were not used.
    pub missing: Vec<(ThemeSource, ItemId)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u8) -> ItemId {
        ItemId::parse(&format!("0193b6c2-6d1e-7c55-9a0e-2f4d9c1b7a{n:02}")).unwrap()
    }

    #[test]
    fn the_rule() {
        let rule = ThemeRule {
            default: Some(id(1)),
            default_bible: Some(id(2)),
            service: Some(id(3)),
            ..ThemeRule::default()
        };
        let all = |_: &ItemId| true;
        let pick = |item, scripture| rule.choose(item, scripture, all);
        assert_eq!(pick(Some(id(9)), false).source, ThemeSource::Item);
        assert_eq!(pick(None, false).theme, Some(id(3)));
        assert_eq!(pick(None, false).source, ThemeSource::Service);
        // Scripture prefers a Bible theme to the service's theme.
        assert_eq!(pick(None, true).source, ThemeSource::DefaultBible);
        assert_eq!(pick(Some(id(9)), true).source, ThemeSource::Item);
        // Without a service, the default.
        let library = ThemeRule::library(&LibraryThemes {
            default: Some(id(1)),
            ..LibraryThemes::default()
        });
        assert_eq!(library.choose(None, true, all).source, ThemeSource::Default);
        // Themes the library does not have are skipped.
        let choice = rule.choose(Some(id(9)), false, |d| *d == id(1));
        assert_eq!(choice.source, ThemeSource::Default);
        assert_eq!(
            choice.missing,
            [(ThemeSource::Item, id(9)), (ThemeSource::Service, id(3))]
        );
        let none = ThemeRule::default().choose(None, false, all);
        assert_eq!((none.theme, none.source), (None, ThemeSource::Builtin));
    }

    /// Every theme set: default 1, Bible 2, service 3, service Bible 4,
    /// and the entry's 5 when `entry`. The item's own is 9.
    fn everything(level: ThemeLevel, entry: bool) -> ThemeRule {
        ThemeRule {
            default: Some(id(1)),
            default_bible: Some(id(2)),
            service: Some(id(3)),
            service_bible: Some(id(4)),
            entry: entry.then(|| id(5)),
            level,
        }
    }

    fn order(rule: &ThemeRule, scripture: bool) -> Vec<ThemeSource> {
        rule.candidates(Some(id(9)), scripture)
            .into_iter()
            .map(|(source, _)| source)
            .collect()
    }

    #[test]
    fn each_level_leaves_themes_out() {
        use ThemeSource::{Default, DefaultBible, Entry, Item, Service, ServiceBible};
        let item = everything(ThemeLevel::Item, true);
        assert_eq!(order(&item, false), [Entry, Item, Service, Default]);
        assert_eq!(
            order(&item, true),
            [Entry, Item, ServiceBible, DefaultBible, Service, Default]
        );
        let service = everything(ThemeLevel::Service, true);
        assert_eq!(order(&service, false), [Entry, Service, Default]);
        assert_eq!(
            order(&service, true),
            [Entry, ServiceBible, DefaultBible, Service, Default]
        );
        let global = everything(ThemeLevel::Global, true);
        assert_eq!(order(&global, false), [Entry, Default]);
        // Passages keep the library's Bible theme at every level.
        assert_eq!(order(&global, true), [Entry, DefaultBible, Default]);
    }

    #[test]
    fn the_level_decides_what_shows() {
        let all = |_: &ItemId| true;
        let pick = |level, scripture| everything(level, false).choose(Some(id(9)), scripture, all);
        assert_eq!(pick(ThemeLevel::Item, false).theme, Some(id(9)));
        assert_eq!(pick(ThemeLevel::Service, false).theme, Some(id(3)));
        assert_eq!(pick(ThemeLevel::Global, false).theme, Some(id(1)));
        assert_eq!(pick(ThemeLevel::Global, false).source, ThemeSource::Default);
        assert_eq!(pick(ThemeLevel::Service, true).theme, Some(id(4)));
        assert_eq!(pick(ThemeLevel::Global, true).theme, Some(id(2)));
        // An entry's own theme wins at every level.
        for level in ThemeLevel::ALL {
            let choice = everything(level, true).choose(Some(id(9)), false, all);
            assert_eq!(choice.source, ThemeSource::Entry);
        }
        // At service level without a service theme, the default.
        let rule = ThemeRule {
            service: None,
            ..everything(ThemeLevel::Service, false)
        };
        assert_eq!(rule.choose(Some(id(9)), false, all).theme, Some(id(1)));
        assert!(ThemeLevel::Global.decided(ThemeSource::Default));
        assert!(!ThemeLevel::Global.decided(ThemeSource::DefaultBible));
        assert!(!ThemeLevel::Item.decided(ThemeSource::Default));
        assert_eq!(ThemeLevel::from_name("global"), Some(ThemeLevel::Global));
    }
}

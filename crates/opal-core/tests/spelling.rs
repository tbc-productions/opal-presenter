//! Spell checking: the setting (`settings.set_spelling`), the computer's
//! languages (`spelling.languages`), and ignoring or learning a word
//! (`spelling.ignore`, `spelling.learn`) through the spell checker's port.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use opal_api::{
    ApiError, Event, GetSettings, IgnoreSpelling, LearnSpelling, ListSpellingLanguages,
    SetSpelling, SpellingLanguage, SpellingLanguages, SpellingSettings,
};
use opal_core::CoreBuilder;
use opal_core::ports::SpellPort;

/// A spell checker that remembers what it was told.
#[derive(Default)]
struct Told(Mutex<Vec<String>>);

impl SpellPort for Told {
    fn languages(&self) -> SpellingLanguages {
        SpellingLanguages {
            available: true,
            system: Some("en-AU".into()),
            languages: vec![SpellingLanguage {
                tag: "en-AU".into(),
                name: "English (Australia)".into(),
            }],
        }
    }

    fn ignore(&self, word: &str) {
        self.0.lock().unwrap().push(format!("ignore {word}"));
    }

    fn learn(&self, word: &str) {
        self.0.lock().unwrap().push(format!("learn {word}"));
    }
}

fn settings_file(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("opal-core-spelling-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("settings.json")
}

#[tokio::test]
async fn spelling_is_on_in_the_computers_language_until_changed_and_remembered() {
    let file = settings_file("setting");
    let core = CoreBuilder::new().settings_file(&file).spawn();
    let spelling = core.ask(GetSettings {}).await.unwrap().spelling;
    assert_eq!(
        spelling,
        SpellingSettings {
            on: true,
            language: None
        }
    );

    let receipt = core
        .dispatch(SetSpelling {
            on: false,
            language: Some(" en-GB ".into()),
        })
        .await
        .unwrap();
    let changed = SpellingSettings {
        on: false,
        language: Some("en-GB".into()),
    };
    assert_eq!(
        receipt.events,
        [Event::SpellingChanged {
            spelling: changed.clone()
        }]
    );
    // The same again changes nothing.
    let receipt = core
        .dispatch(SetSpelling {
            on: false,
            language: Some("en-GB".into()),
        })
        .await
        .unwrap();
    assert_eq!(receipt.events, []);
    // An empty language is refused: null means the computer's own.
    assert!(matches!(
        core.dispatch(SetSpelling {
            on: true,
            language: Some(String::new()),
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));

    drop(core);
    let again = CoreBuilder::new().settings_file(&file).spawn();
    assert_eq!(again.ask(GetSettings {}).await.unwrap().spelling, changed);
    let _ = std::fs::remove_dir_all(file.parent().unwrap());
}

#[tokio::test]
async fn languages_come_from_the_spell_checker() {
    let none = CoreBuilder::new().spawn();
    let languages = none.ask(ListSpellingLanguages {}).await.unwrap();
    assert!(!languages.available);

    let core = CoreBuilder::new()
        .spell_port(Arc::new(Told::default()))
        .spawn();
    let languages = core.ask(ListSpellingLanguages {}).await.unwrap();
    assert!(languages.available);
    assert_eq!(languages.languages[0].tag, "en-AU");
}

#[tokio::test]
async fn ignored_and_learnt_words_reach_the_spell_checker() {
    let told = Arc::new(Told::default());
    let core = CoreBuilder::new().spell_port(told.clone()).spawn();
    let receipt = core
        .dispatch(IgnoreSpelling {
            word: "lanturn ".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.events,
        [Event::SpellingWordAccepted {
            word: "lanturn".into()
        }]
    );
    core.dispatch(LearnSpelling {
        word: "Kookaburra".into(),
    })
    .await
    .unwrap();
    assert!(matches!(
        core.dispatch(LearnSpelling {
            word: "two words".into()
        })
        .await,
        Err(ApiError::InvalidArguments { .. })
    ));
    assert_eq!(
        *told.0.lock().unwrap(),
        ["ignore lanturn", "learn Kookaburra"]
    );
}

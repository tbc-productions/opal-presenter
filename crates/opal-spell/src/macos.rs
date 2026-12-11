//! macOS: the system’s `NSSpellChecker`, the same one every Mac app uses, with
//! the dictionaries and learnt words set in System Settings.
//!
//! Apple’s headers don’t tie `NSSpellChecker` to the main thread, so it is
//! used from the checker's own thread, each call in an autorelease pool.

#![allow(unsafe_code)]

use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::NSSpellChecker;
use objc2_foundation::{NSLocale, NSRange, NSString};

use crate::{Backend, normal_tag};

pub struct Mac {
    checker: Retained<NSSpellChecker>,
    /// The document words are checked in, which the checker keeps apart
    /// from other apps'.
    document: isize,
}

impl Mac {
    pub fn new() -> Option<Self> {
        autoreleasepool(|_| {
            let checker = NSSpellChecker::sharedSpellChecker();
            let document = NSSpellChecker::uniqueSpellDocumentTag();
            Some(Self { checker, document })
        })
    }
}

/// The form `NSSpellChecker` names languages in (`en_AU`).
fn mac_tag(tag: &str) -> Retained<NSString> {
    NSString::from_str(&tag.replace('-', "_"))
}

impl Backend for Mac {
    fn system_language(&mut self) -> Option<String> {
        autoreleasepool(|_| {
            let language = self.checker.language().to_string();
            (!language.is_empty()).then(|| normal_tag(&language))
        })
    }

    fn languages(&mut self) -> Vec<String> {
        autoreleasepool(|_| {
            self.checker
                .availableLanguages()
                .to_vec()
                .iter()
                .map(|tag| normal_tag(&tag.to_string()))
                .collect()
        })
    }

    fn display_name(&mut self, tag: &str) -> Option<String> {
        autoreleasepool(|_| {
            let name = NSLocale::currentLocale()
                .localizedStringForLocaleIdentifier(&mac_tag(tag))
                .to_string();
            (!name.is_empty()).then_some(name)
        })
    }

    fn is_correct(&mut self, word: &str, language: &str) -> bool {
        autoreleasepool(|_| {
            let text = NSString::from_str(word);
            let language = mac_tag(language);
            // SAFETY: a null word count is allowed.
            let found = unsafe {
                self.checker
                    .checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                        &text,
                        0,
                        Some(&language),
                        false,
                        self.document,
                        std::ptr::null_mut(),
                    )
            };
            found.length == 0
        })
    }

    fn suggest(&mut self, word: &str, language: &str) -> Vec<String> {
        autoreleasepool(|_| {
            let text = NSString::from_str(word);
            let language = mac_tag(language);
            self.checker
                .guessesForWordRange_inString_language_inSpellDocumentWithTag(
                    NSRange::new(0, text.length()),
                    &text,
                    Some(&language),
                    self.document,
                )
                .map_or_else(Vec::new, |guesses| {
                    guesses.to_vec().iter().map(ToString::to_string).collect()
                })
        })
    }

    fn learn(&mut self, word: &str, _language: &str) {
        autoreleasepool(|_| {
            self.checker.learnWord(&NSString::from_str(word));
        });
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        autoreleasepool(|_| {
            self.checker.closeSpellDocumentWithTag(self.document);
        });
    }
}

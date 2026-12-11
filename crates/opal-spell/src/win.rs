//! Windows: the system's spell checking API (`ISpellCheckerFactory` and
//! `ISpellChecker`), with the languages and dictionaries set in Windows
//! Settings. COM is started on the checker's own thread.

#![allow(unsafe_code)]

use std::collections::HashMap;

use ::windows::Win32::Globalization::{
    GetLocaleInfoEx, GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory,
    LOCALE_SLOCALIZEDDISPLAYNAME, SpellCheckerFactory,
};
use ::windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    IEnumString,
};
use ::windows::core::{HSTRING, PWSTR};

use crate::{Backend, normal_tag};

pub struct Win {
    factory: ISpellCheckerFactory,
    checkers: HashMap<String, ISpellChecker>,
}

impl Win {
    pub fn new() -> Option<Self> {
        // SAFETY: COM is started once on this thread, which keeps it.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            Some(Self {
                factory,
                checkers: HashMap::new(),
            })
        }
    }

    fn checker(&mut self, language: &str) -> Option<&ISpellChecker> {
        if !self.checkers.contains_key(language) {
            let tag = HSTRING::from(language);
            // SAFETY: the factory is a live COM object on this thread.
            let checker = unsafe {
                let supported = self.factory.IsSupported(&tag).ok()?;
                if !supported.as_bool() {
                    return None;
                }
                self.factory.CreateSpellChecker(&tag).ok()?
            };
            self.checkers.insert(language.to_owned(), checker);
        }
        self.checkers.get(language)
    }
}

/// Every string an `IEnumString` holds, freeing each.
fn strings(list: &IEnumString) -> Vec<String> {
    let mut found = Vec::new();
    loop {
        let mut one = [PWSTR::null()];
        let mut fetched = 0u32;
        // SAFETY: room for one string; COM allocated it, so COM frees it.
        unsafe {
            if list.Next(&mut one, Some(&raw mut fetched)).is_err() || fetched == 0 {
                break;
            }
            if let Ok(text) = one[0].to_string() {
                found.push(text);
            }
            CoTaskMemFree(Some(one[0].0 as *const _));
        }
    }
    found
}

impl Backend for Win {
    fn system_language(&mut self) -> Option<String> {
        let mut name = [0u16; 85];
        // SAFETY: the buffer is as long as the longest locale name.
        let length = unsafe { GetUserDefaultLocaleName(&mut name) };
        if length <= 1 {
            return None;
        }
        let tag = String::from_utf16_lossy(&name[..usize::try_from(length - 1).ok()?]);
        if self.checker(&tag).is_some() {
            return Some(normal_tag(&tag));
        }
        // The nearest language there is a dictionary for.
        let base = tag.split('-').next().unwrap_or_default().to_owned();
        self.languages()
            .into_iter()
            .find(|other| other == &base || other.starts_with(&format!("{base}-")))
    }

    fn languages(&mut self) -> Vec<String> {
        // SAFETY: the factory is a live COM object on this thread.
        unsafe { self.factory.SupportedLanguages() }.map_or_else(
            |_| Vec::new(),
            |list| strings(&list).iter().map(|t| normal_tag(t)).collect(),
        )
    }

    fn display_name(&mut self, tag: &str) -> Option<String> {
        let tag = HSTRING::from(tag);
        let mut name = [0u16; 256];
        // SAFETY: the buffer's length is passed with it.
        let length =
            unsafe { GetLocaleInfoEx(&tag, LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut name)) };
        let length = usize::try_from(length).ok()?.checked_sub(1)?;
        (length > 0).then(|| String::from_utf16_lossy(&name[..length]))
    }

    fn is_correct(&mut self, word: &str, language: &str) -> bool {
        let Some(checker) = self.checker(language) else {
            return true;
        };
        let word = HSTRING::from(word);
        // SAFETY: the checker is a live COM object on this thread.
        unsafe {
            let Ok(errors) = checker.Check(&word) else {
                return true;
            };
            let mut error = None;
            // S_OK with an error: misspelt; S_FALSE: no errors.
            errors.Next(&raw mut error).is_err() || error.is_none()
        }
    }

    fn suggest(&mut self, word: &str, language: &str) -> Vec<String> {
        let Some(checker) = self.checker(language) else {
            return Vec::new();
        };
        let word = HSTRING::from(word);
        // SAFETY: the checker is a live COM object on this thread.
        unsafe { checker.Suggest(&word) }.map_or_else(|_| Vec::new(), |list| strings(&list))
    }

    fn learn(&mut self, word: &str, language: &str) {
        if let Some(checker) = self.checker(language) {
            let word = HSTRING::from(word);
            // SAFETY: the checker is a live COM object on this thread.
            let _ = unsafe { checker.Add(&word) };
        }
    }
}

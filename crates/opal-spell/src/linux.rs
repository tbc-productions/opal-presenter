//! Linux: Enchant 2, which fronts Hunspell, Nuspell, Aspell and others with
//! the dictionaries the distribution installed. It is loaded when Opal runs,
//! never linked: a computer without it simply has no spell check.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};

use libloading::Library;

use crate::{Backend, normal_tag};

#[repr(C)]
struct Broker(c_void);
#[repr(C)]
struct Dict(c_void);

type DescribeFn = unsafe extern "C" fn(
    tag: *const c_char,
    provider_name: *const c_char,
    provider_desc: *const c_char,
    provider_file: *const c_char,
    user_data: *mut c_void,
);

/// Enchant's functions Opal uses, from the library loaded at run time.
struct Api {
    broker_init: unsafe extern "C" fn() -> *mut Broker,
    broker_free: unsafe extern "C" fn(*mut Broker),
    request_dict: unsafe extern "C" fn(*mut Broker, *const c_char) -> *mut Dict,
    free_dict: unsafe extern "C" fn(*mut Broker, *mut Dict),
    dict_exists: unsafe extern "C" fn(*mut Broker, *const c_char) -> c_int,
    list_dicts: unsafe extern "C" fn(*mut Broker, DescribeFn, *mut c_void),
    check: unsafe extern "C" fn(*mut Dict, *const c_char, isize) -> c_int,
    suggest: unsafe extern "C" fn(*mut Dict, *const c_char, isize, *mut usize) -> *mut *mut c_char,
    free_strings: unsafe extern "C" fn(*mut Dict, *mut *mut c_char),
    add: unsafe extern "C" fn(*mut Dict, *const c_char, isize),
}

pub struct Enchant {
    api: Api,
    broker: *mut Broker,
    dicts: HashMap<String, *mut Dict>,
    // Kept last, so the library outlives everything taken from it.
    _library: Library,
}

impl Enchant {
    pub fn new() -> Option<Self> {
        // SAFETY: Enchant's library runs no code of note when loaded, and
        // each symbol is read with the type Enchant 2's header gives it.
        unsafe {
            let library = ["libenchant-2.so.2", "libenchant-2.so"]
                .into_iter()
                .find_map(|name| Library::new(name).ok())?;
            macro_rules! symbol {
                ($name:literal) => {
                    *library.get($name).ok()?
                };
            }
            let api = Api {
                broker_init: symbol!(b"enchant_broker_init\0"),
                broker_free: symbol!(b"enchant_broker_free\0"),
                request_dict: symbol!(b"enchant_broker_request_dict\0"),
                free_dict: symbol!(b"enchant_broker_free_dict\0"),
                dict_exists: symbol!(b"enchant_broker_dict_exists\0"),
                list_dicts: symbol!(b"enchant_broker_list_dicts\0"),
                check: symbol!(b"enchant_dict_check\0"),
                suggest: symbol!(b"enchant_dict_suggest\0"),
                free_strings: symbol!(b"enchant_dict_free_string_list\0"),
                add: symbol!(b"enchant_dict_add\0"),
            };
            let broker = (api.broker_init)();
            if broker.is_null() {
                return None;
            }
            Some(Self {
                api,
                broker,
                dicts: HashMap::new(),
                _library: library,
            })
        }
    }

    fn dict(&mut self, language: &str) -> Option<*mut Dict> {
        if let Some(&dict) = self.dicts.get(language) {
            return Some(dict);
        }
        let tag = CString::new(language.replace('-', "_")).ok()?;
        // SAFETY: the broker is live and the tag ends in a nul.
        let dict = unsafe {
            if (self.api.dict_exists)(self.broker, tag.as_ptr()) == 0 {
                return None;
            }
            (self.api.request_dict)(self.broker, tag.as_ptr())
        };
        if dict.is_null() {
            return None;
        }
        self.dicts.insert(language.to_owned(), dict);
        Some(dict)
    }
}

unsafe extern "C" fn describe(
    tag: *const c_char,
    _provider_name: *const c_char,
    _provider_desc: *const c_char,
    _provider_file: *const c_char,
    user_data: *mut c_void,
) {
    // SAFETY: `user_data` is the list `languages` passed, and `tag` is a
    // nul-terminated string Enchant owns for this call.
    unsafe {
        let found = &mut *user_data.cast::<Vec<String>>();
        if !tag.is_null() {
            found.push(normal_tag(&CStr::from_ptr(tag).to_string_lossy()));
        }
    }
}

impl Backend for Enchant {
    fn system_language(&mut self) -> Option<String> {
        let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty() && value != "C" && value != "POSIX")?;
        let tag = normal_tag(&locale);
        if self.dict(&tag).is_some() {
            return Some(tag);
        }
        let base = tag.split('-').next().unwrap_or_default().to_owned();
        self.dict(&base).is_some().then_some(base)
    }

    fn languages(&mut self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        // SAFETY: the callback only runs during this call, with `found`.
        unsafe {
            (self.api.list_dicts)(self.broker, describe, (&raw mut found).cast());
        }
        found.sort();
        found.dedup();
        found
    }

    fn is_correct(&mut self, word: &str, language: &str) -> bool {
        let Some(dict) = self.dict(language) else {
            return true;
        };
        let Ok(length) = isize::try_from(word.len()) else {
            return true;
        };
        // SAFETY: the dictionary is live, and the word's length is passed.
        unsafe { (self.api.check)(dict, word.as_ptr().cast(), length) <= 0 }
    }

    fn suggest(&mut self, word: &str, language: &str) -> Vec<String> {
        let Some(dict) = self.dict(language) else {
            return Vec::new();
        };
        let Ok(length) = isize::try_from(word.len()) else {
            return Vec::new();
        };
        let mut count = 0usize;
        // SAFETY: Enchant gives `count` strings, freed with its own call.
        unsafe {
            let list = (self.api.suggest)(dict, word.as_ptr().cast(), length, &raw mut count);
            if list.is_null() {
                return Vec::new();
            }
            let found = (0..count)
                .filter_map(|i| {
                    let item = *list.add(i);
                    (!item.is_null()).then(|| CStr::from_ptr(item).to_string_lossy().into_owned())
                })
                .collect();
            (self.api.free_strings)(dict, list);
            found
        }
    }

    fn learn(&mut self, word: &str, language: &str) {
        if let (Some(dict), Ok(length)) = (self.dict(language), isize::try_from(word.len())) {
            // SAFETY: the dictionary is live, and the word's length is passed.
            unsafe { (self.api.add)(dict, word.as_ptr().cast(), length) };
        }
    }
}

impl Drop for Enchant {
    fn drop(&mut self) {
        // SAFETY: each dictionary came from this broker, freed once.
        unsafe {
            for (_, dict) in self.dicts.drain() {
                (self.api.free_dict)(self.broker, dict);
            }
            (self.api.broker_free)(self.broker);
        }
    }
}

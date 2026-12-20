//! UI strings in 18 languages. The tables in `i18n/data.rs` are generated from the brand kit's i18n.js by
//! `python tools/gen_i18n.py`; plural rules, language matching and the current language live here.
//! Every language except en and es is a draft that needs native review.
mod data;

pub use data::{Plural, Strings, LANGS};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Index into `LANGS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Lang(pub usize);

impl Lang {
    pub const EN: Lang = Lang(0);

    pub fn code(self) -> &'static str {
        LANGS[self.0].0
    }

    pub fn name(self) -> &'static str {
        LANGS[self.0].1
    }

    pub fn all() -> impl Iterator<Item = Lang> {
        (0..LANGS.len()).map(Lang)
    }
}

pub fn from_code(code: &str) -> Option<Lang> {
    LANGS.iter().position(|(c, _)| c.eq_ignore_ascii_case(code)).map(Lang)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    One,
    Few,
    Many,
    Other,
}

/// CLDR cardinal category of a whole number `n` in `lang`.
pub fn category(lang: Lang, n: u64) -> Category {
    let (m10, m100) = (n % 10, n % 100);
    let slavic_few = (2..=4).contains(&m10) && !(12..=14).contains(&m100);
    match lang.code() {
        "fr" | "pt-BR" | "hi" if n <= 1 => Category::One,
        "fr" | "pt-BR" | "hi" => Category::Other,
        "pl" if n == 1 => Category::One,
        "pl" if slavic_few => Category::Few,
        "pl" => Category::Many,
        "ru" | "uk" if m10 == 1 && m100 != 11 => Category::One,
        "ru" | "uk" if slavic_few => Category::Few,
        "ru" | "uk" => Category::Many,
        "id" | "vi" | "zh-Hans" | "zh-Hant" | "ja" | "ko" => Category::Other,
        _ if n == 1 => Category::One,
        _ => Category::Other,
    }
}

impl Plural {
    pub fn pick(&self, lang: Lang, n: u64) -> &'static str {
        let s = match category(lang, n) {
            Category::One => self.one,
            Category::Few => self.few,
            Category::Many => self.many,
            Category::Other => self.other,
        };
        if s.is_empty() { self.other } else { s }
    }
}

/// Best match for a user's preferred UI languages (BCP-47 tags, most preferred first); English if none match.
pub fn resolve(preferred: &[&str]) -> Lang {
    for tag in preferred {
        let t = tag.to_ascii_lowercase().replace('_', "-");
        let mut parts = t.split('-');
        let primary = parts.next().unwrap_or("");
        let rest: Vec<&str> = parts.collect();
        let code = match primary {
            "zh" if rest.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo")) => "zh-Hant",
            "zh" => "zh-Hans",
            "pt" => "pt-BR",
            "in" => "id",
            p => p,
        };
        if let Some(l) = from_code(code) {
            return l;
        }
    }
    Lang::EN
}

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang.0, Relaxed);
}

pub fn current() -> Lang {
    Lang(CURRENT.load(Relaxed))
}

/// Strings in the current language.
pub fn t() -> &'static Strings {
    &data::STRINGS[current().0]
}

pub fn strings(lang: Lang) -> &'static Strings {
    &data::STRINGS[lang.0]
}

/// `template` with `{e}` replaced by `err`.
pub fn fill(template: &str, err: impl std::fmt::Display) -> String {
    template.replace("{e}", &err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use Category::*;

    fn l(code: &str) -> Lang {
        from_code(code).unwrap()
    }

    #[test]
    fn plural_categories() {
        let cat = |c: &str, n| category(l(c), n);
        assert_eq!((cat("en", 1), cat("en", 2), cat("en", 0)), (One, Other, Other));
        assert_eq!((cat("fr", 0), cat("fr", 1), cat("fr", 2)), (One, One, Other));
        assert_eq!([1, 2, 5, 22, 25, 12, 112].map(|n| cat("pl", n)), [One, Few, Many, Few, Many, Many, Many]);
        assert_eq!([1, 2, 5, 11, 21, 111, 104].map(|n| cat("ru", n)), [One, Few, Many, Many, One, Many, Few]);
        assert_eq!((cat("uk", 3), cat("hi", 0), cat("ja", 1), cat("tr", 1), cat("pt-BR", 0)), (Few, One, Other, One, One));
    }

    #[test]
    fn picks_forms_with_fallback() {
        assert_eq!(strings(l("en")).cap.pick(l("en"), 1), "bounce blocked this session");
        assert_eq!(strings(l("ru")).cap.pick(l("ru"), 5), "ложных нажатий заблокировано за сеанс");
        assert_eq!(strings(l("es")).cap.pick(l("es"), 0), "rebotes bloqueados en esta sesión");
    }

    #[test]
    fn resolves_windows_tags() {
        let r = |t: &str| resolve(&[t]).code();
        assert_eq!([r("zh-CN"), r("zh-SG"), r("zh-Hans-CN"), r("zh-TW"), r("zh-HK"), r("zh-Hant")], ["zh-Hans", "zh-Hans", "zh-Hans", "zh-Hant", "zh-Hant", "zh-Hant"]);
        assert_eq!([r("pt-PT"), r("pt-BR"), r("es-PE"), r("de-AT"), r("en-GB")], ["pt-BR", "pt-BR", "es", "de", "en"]);
        assert_eq!(resolve(&["ar-SA", "uk-UA"]).code(), "uk");
        assert_eq!(resolve(&["ar-SA"]), Lang::EN);
        assert_eq!(resolve(&[]), Lang::EN);
    }

    #[test]
    fn every_language_is_complete() {
        for lang in Lang::all() {
            let s = strings(lang);
            for v in [s.state_on, s.kb, s.ms, s.quit, s.lang, s.auto, s.s_title, s.u_done, s.e_launch, s.cap.pick(lang, 1), s.cap.pick(lang, 5), s.names.lclick, s.names.x2] {
                assert!(!v.is_empty(), "{}", lang.code());
            }
            assert!(s.e_launch.contains("{e}") && s.e_reg.contains("{e}"), "{}", lang.code());
        }
        assert_eq!(LANGS.len(), 18);
    }
}

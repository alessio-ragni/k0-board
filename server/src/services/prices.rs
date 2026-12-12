//! `server/prices.js`: what a request would have cost at the public API price list.
//!
//! With a subscription nobody pays per message, so this is not a bill: it is the one yardstick
//! that puts a Fable hour and a Haiku hour on the same scale. Anthropic's first-party rates,
//! dollars per million tokens, as published on [`LIST_DATE`]. Cache writes are 1.25× input for
//! the five-minute lifetime and 2× for the hour; cache reads 0.1× input, except on Fable 5.1,
//! whose reads are a flat $0.25. Fast mode on Opus 5 is twice the standard rate, applied to the
//! whole request.
//!
//! A model that is not in the table costs `None`, never zero: a page that added up an unknown
//! model as free would be telling you the wrong thing with complete confidence.

/// `LIST_DATE`.
pub const LIST_DATE: &str = "2026-06-24";

struct Rate {
    input: f64,
    output: f64,
    read: Option<f64>,
    fast: Option<f64>,
}

const fn rate(input: f64, output: f64, read: Option<f64>, fast: Option<f64>) -> Rate {
    Rate { input, output, read, fast }
}

/// `RATES`.
const RATES: [(&str, Rate); 11] = [
    ("claude-fable-5-1", rate(10.0, 50.0, Some(0.25), None)),
    ("claude-fable-5", rate(10.0, 50.0, Some(1.0), None)),
    ("claude-mythos-5-1", rate(10.0, 50.0, Some(0.25), None)),
    ("claude-mythos-5", rate(10.0, 50.0, Some(1.0), None)),
    ("claude-opus-5", rate(5.0, 25.0, None, Some(2.0))),
    ("claude-opus-4-8", rate(5.0, 25.0, None, Some(2.0))),
    ("claude-opus-4-7", rate(5.0, 25.0, None, None)),
    ("claude-opus-4-6", rate(5.0, 25.0, None, None)),
    ("claude-sonnet-5", rate(2.0, 10.0, None, None)),
    ("claude-sonnet-4-6", rate(3.0, 15.0, None, None)),
    ("claude-haiku-4-5", rate(1.0, 5.0, None, None)),
];

fn rate_of(model: &str) -> Option<&'static Rate> {
    let id = model_id(model);
    RATES.iter().find(|(name, _)| *name == id).map(|(_, r)| r)
}

/// `modelId(raw)`: `claude-haiku-4-5-20251001` is `claude-haiku-4-5` — the snapshot date
/// changes nothing here. `raw` is already `String(raw || '')`.
pub fn model_id(raw: &str) -> String {
    let m = k0_core::js::trim(raw);
    let b = m.as_bytes();
    // `/-\d{8}$/`
    if b.len() >= 9 && b[b.len() - 9] == b'-' && b[b.len() - 8..].iter().all(u8::is_ascii_digit) {
        return m[..m.len() - 9].to_string();
    }
    m.to_string()
}

/// `known(model)`.
pub fn known(model: &str) -> bool {
    rate_of(model).is_some()
}

/// The shape k0 keeps, not the API's. Thinking tokens are already inside `output` — the API
/// bills them as output — so they are not added a second time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tokens {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub write_5m: f64,
    pub write_1h: f64,
}

/// `cost(model, tokens, speed)`: dollars for one request, or `None` for a model not on the list.
pub fn cost(model: &str, t: &Tokens, speed: &str) -> Option<f64> {
    let r = rate_of(model)?;
    let read = r.read.unwrap_or(r.input * 0.1);
    // Same order of operations as prices.js, so the doubles come out the same.
    let per_million = t.input * r.input
        + t.output * r.output
        + t.cache_read * read
        + t.write_5m * r.input * 1.25
        + t.write_1h * r.input * 2.0;
    let fast = if speed == "fast" { r.fast.unwrap_or(1.0) } else { 1.0 };
    Some((per_million * fast) / 1e6)
}

#[cfg(test)]
mod tests {
    //! The `prices` section of `test/usage.test.mjs`.
    use super::*;

    fn t(f: impl FnOnce(&mut Tokens)) -> Tokens {
        let mut x = Tokens::default();
        f(&mut x);
        x
    }

    #[test]
    fn prices() {
        let opus = "claude-opus-5";
        assert_eq!(cost(opus, &t(|x| x.input = 1e6), "standard"), Some(5.0), "a million input tokens on Opus 5");
        assert_eq!(cost(opus, &t(|x| x.output = 1e6), "standard"), Some(25.0), "a million output tokens on Opus 5");
        assert_eq!(cost(opus, &t(|x| x.cache_read = 1e6), "standard"), Some(0.5), "cache reads are a tenth of input");
        assert_eq!(cost(opus, &t(|x| x.write_5m = 1e6), "standard"), Some(6.25), "a five-minute cache write is 1.25× input");
        assert_eq!(cost(opus, &t(|x| x.write_1h = 1e6), "standard"), Some(10.0), "an hour-long cache write is 2× input");
        assert_eq!(
            cost(opus, &t(|x| { x.input = 1e6; x.output = 1e6 }), "fast"),
            Some(60.0),
            "fast mode doubles the whole request"
        );
        assert_eq!(
            cost("claude-sonnet-5", &t(|x| x.input = 1e6), "fast"),
            Some(2.0),
            "fast mode changes nothing where there is none"
        );
        assert_eq!(
            cost("claude-fable-5-1", &t(|x| x.cache_read = 1e6), "standard"),
            Some(0.25),
            "Fable 5.1 reads its cache at a flat $0.25"
        );
        assert_eq!(model_id("claude-haiku-4-5-20251001"), "claude-haiku-4-5", "the snapshot date is not part of the name");
        assert!(known("claude-haiku-4-5-20251001"), "a dated model still has a price");
        assert_eq!(
            cost("claude-opus-9", &t(|x| x.input = 1e6), "standard"),
            None,
            "a model not on the list has no price, not a zero one"
        );
        assert_eq!(model_id("  claude-opus-5 "), "claude-opus-5");
        assert_eq!(model_id("x-2025100"), "x-2025100");
    }
}

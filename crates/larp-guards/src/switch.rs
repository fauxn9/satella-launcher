//! The fixes' switches in the environment.

/// Whether the switch `name` is on, for one that is on by itself: unless it says `0`, `off`, `false` or `no`.
pub fn on_by_default(name: &str) -> bool {
    !off(std::env::var(name).ok().as_deref())
}

fn off(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

#[cfg(test)]
#[test]
fn only_a_word_for_off_turns_one_off() {
    assert!([Some("0"), Some(" Off "), Some("no"), Some("false")].map(off).iter().all(|o| *o));
    assert!([None, Some(""), Some("1"), Some("on")].map(off).iter().all(|o| !*o));
}

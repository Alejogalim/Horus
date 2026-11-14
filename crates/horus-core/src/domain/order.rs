//! Sibling order as fractional index strings.
//!
//! Reordering or nesting a page writes one row: the page's `position` becomes
//! a key strictly between its new neighbours. Nothing else on the device is
//! renumbered, so two devices that reorder different parts of the tree can
//! merge without a conflict beyond last-writer-wins per row.
//!
//! Keys are non-empty strings over [`DIGITS`], and comparing them as bytes is
//! the sibling order. The digits are in ASCII order, so a plain string compare
//! is the intended order.

/// Digits in ascending order. ASCII order matches this order exactly.
const DIGITS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// The order of an empty sibling list.
pub const FIRST: &str = "V";

/// A key strictly between `before` and `after`.
///
/// Either side may be `None` for the ends of the list. The caller must pass
/// `before < after` when both are given.
pub fn between(before: Option<&str>, after: Option<&str>) -> Option<String> {
    match (before, after) {
        (None, None) => Some(FIRST.to_owned()),
        (Some(before), None) => Some(format!("{before}V")),
        (None, Some(after)) => previous(after),
        (Some(before), Some(after)) if before < after => middle(before, after),
        _ => None,
    }
}

fn index(byte: u8) -> Option<usize> {
    DIGITS.iter().position(|digit| *digit == byte)
}

/// A non-empty key below `key`.
fn previous(key: &str) -> Option<String> {
    for (at, byte) in key.bytes().enumerate() {
        let digit = index(byte)?;
        if digit > 0 {
            let mut out = String::from(&key[..at]);
            out.push(DIGITS[digit - 1] as char);
            // A key ending in zero would leave no room below it.
            if digit == 1 {
                out.push('V');
            }
            return Some(out);
        }
    }
    // The key is all zeros; there is nothing below it in this alphabet.
    None
}

fn middle(before: &str, after: &str) -> Option<String> {
    if before.is_empty() {
        return previous(after);
    }
    let left = before.as_bytes();
    let right = after.as_bytes();
    let mut common = 0;
    while common < left.len() && common < right.len() && left[common] == right[common] {
        common += 1;
    }
    if common == before.len() {
        // `before` is a prefix of `after`: go one digit deeper on `after`.
        let tail = middle("", &after[common..])?;
        return Some(format!("{}{tail}", &before[..common]));
    }
    if common == right.len() {
        return None;
    }
    let low = index(left[common])?;
    let high = index(right[common])?;
    if high > low + 1 {
        let digit = DIGITS[(low + high) / 2] as char;
        return Some(format!("{}{digit}", &before[..common]));
    }
    // No digit between the neighbours here: keep `before`'s digit and go
    // above its tail, which stays below `after`'s larger digit.
    let tail = between(Some(&before[common + 1..]), None)?;
    Some(format!("{}{tail}", &before[..=common]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(keys: &[String]) -> bool {
        keys.windows(2).all(|pair| pair[0] < pair[1])
    }

    #[test]
    fn inserts_at_both_ends_and_between_without_renumbering() {
        let mut keys = vec![between(None, None).unwrap()];
        keys.insert(0, between(None, Some(&keys[0])).unwrap());
        assert!(sorted(&keys), "{keys:?}");

        let end = between(keys.last().map(String::as_str), None).unwrap();
        keys.push(end);
        assert!(sorted(&keys), "{keys:?}");

        let mid = between(Some(&keys[0]), Some(&keys[1])).unwrap();
        keys.insert(1, mid);
        assert!(sorted(&keys), "{keys:?}");

        // Repeatedly squeeze into the narrowest gap; the keys grow but order holds.
        for _ in 0..200 {
            let at = keys.len() / 2;
            let next = between(Some(&keys[at]), Some(&keys[at + 1])).unwrap();
            keys.insert(at + 1, next);
            assert!(sorted(&keys), "{keys:?}");
        }
        assert!(keys.len() > 200);
    }

    #[test]
    fn inserting_before_the_first_key_keeps_working() {
        let mut keys = vec!["V".to_owned()];
        for _ in 0..100 {
            let next = between(None, Some(&keys[0])).unwrap();
            keys.insert(0, next);
            assert!(sorted(&keys), "{keys:?}");
        }
        assert!(!keys[0].is_empty());
    }

    #[test]
    fn order_matches_the_creation_order_of_the_migration() {
        let legacy: Vec<String> = (1..=12).map(|n| format!("V{n:05}X")).collect();
        assert!(sorted(&legacy));
        // A page dropped between the tenth and eleventh legacy rows lands in
        // the right place.
        let inserted = between(Some(&legacy[9]), Some(&legacy[10])).unwrap();
        assert!(legacy[9] < inserted && inserted < legacy[10], "{inserted}");
    }

    #[test]
    fn rejects_bad_bounds_and_characters() {
        assert!(between(Some("Z"), Some("A")).is_none());
        assert!(between(Some("a"), Some("a")).is_none());
        assert!(between(None, Some("")).is_none());
    }
}

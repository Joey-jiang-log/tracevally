/// LangSmith-inspired prefix-sortable hierarchical order string.
/// Allows O(log N) prefix queries for an entire turn or sub-branch without recursive SQL JOINs.
/// Example: `t00003.e000042` or `t00003.s01.e000042`.
pub fn make_dotted_order(turn_index: u32, sub_index: Option<u32>, seq: u64) -> String {
    match sub_index {
        Some(sub) => format!("t{:05}.s{:03}.e{:06}", turn_index, sub, seq),
        None => format!("t{:05}.e{:06}", turn_index, seq),
    }
}

pub fn turn_prefix(turn_index: u32) -> String {
    format!("t{:05}.", turn_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotted_order_sorts_chronologically_and_by_turn_prefix() {
        let a = make_dotted_order(1, None, 2);
        let b = make_dotted_order(1, None, 10);
        let c = make_dotted_order(2, None, 1);
        assert!(a < b);
        assert!(b < c);
        assert!(a.starts_with(&turn_prefix(1)));
        assert!(!c.starts_with(&turn_prefix(1)));
    }
}

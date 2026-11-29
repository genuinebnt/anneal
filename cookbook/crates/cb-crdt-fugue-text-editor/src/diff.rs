//! The text diff behind `Peer::set_text`: an LCS diff with common prefix and suffix trimmed, returned in document
//! order so the edits can be applied one by one.

#[derive(Debug, PartialEq)]
pub(crate) enum Edit {
    Del(usize), // delete the OLD char at this old index (ids are resolved before any edit)
    Ins(usize, char), // insert at this index of the NEW text (== current index when edits are applied in order)
}
/// LCS diff with common prefix/suffix trimming. Edits are returned in document order, so applying them one by one is valid
/// as long as deletes address OLD indices (stable ids) and inserts address NEW indices (growing prefix is already correct).
pub(crate) fn diff(old: &[char], new: &[char]) -> Vec<Edit> {
    let pre = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suf = old[pre..]
        .iter()
        .rev()
        .zip(new[pre..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (o, n) = (&old[pre..old.len() - suf], &new[pre..new.len() - suf]);
    let mut t = vec![vec![0usize; n.len() + 1]; o.len() + 1];
    for i in (0..o.len()).rev() {
        for j in (0..n.len()).rev() {
            t[i][j] = if o[i] == n[j] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut edits) = (0, 0, vec![]);
    while i < o.len() || j < n.len() {
        if i < o.len() && j < n.len() && o[i] == n[j] {
            i += 1;
            j += 1;
        } else if i < o.len() && (j == n.len() || t[i + 1][j] >= t[i][j + 1]) {
            edits.push(Edit::Del(pre + i));
            i += 1;
        } else {
            edits.push(Edit::Ins(pre + j, n[j]));
            j += 1;
        }
    }
    edits
}
pub(crate) fn lcs_len(a: &[char], b: &[char]) -> usize {
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut diag = 0;
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = if x == y {
                diag + 1
            } else {
                row[j + 1].max(row[j])
            };
            diag = up;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn a_changed_middle_is_one_delete_and_one_insert() {
        assert_eq!(
            diff(&chars("abc"), &chars("axc")),
            vec![Edit::Del(1), Edit::Ins(1, 'x')]
        );
        assert_eq!(diff(&chars("same"), &chars("same")), vec![]);
    }

    #[test]
    fn the_edit_count_is_old_plus_new_minus_twice_the_lcs() {
        let (o, n) = (chars("kitten"), chars("sitting"));
        assert_eq!(lcs_len(&o, &n), 4);
        assert_eq!(diff(&o, &n).len(), o.len() + n.len() - 2 * 4);
    }
}

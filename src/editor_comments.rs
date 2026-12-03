//! Pure line comment transformations for the editor; no execution or file I/O.
use crate::mcp::MAX_SOURCE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action { Comment, Uncomment }

#[derive(Debug, PartialEq, Eq)]
pub struct Edit {
    pub source: String,
    /// Character indices, in the original selection's direction (not byte offsets).
    pub anchor: usize,
    pub cursor: usize,
}

/// Edit every selected nonblank line, or the cursor's current line.
/// A selection ending at the start of the next line excludes that line.
/// Comment adds one layer, even to existing comments; Uncomment removes one
/// leading '#' and at most one following ASCII space. No syntax rewriting.
pub fn transform(source: &str, anchor: usize, cursor: usize, action: Action)
    -> Result<Edit, &'static str> {
    if source.len() > MAX_SOURCE { return Err("Source exceeds 64 KiB"); }
    let count = source.chars().count();
    if anchor > count || cursor > count { return Err("Invalid editor selection"); }
    let (lo, hi) = (anchor.min(cursor), anchor.max(cursor));
    let last = if lo == hi { hi } else { hi - 1 };
    let mut edits = Vec::new();
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let len = line.chars().count();
        let body = line.trim_end_matches('\n').trim_end_matches('\r');
        let indent = body.bytes().take_while(|b| matches!(b, b' ' | b'\t')).count();
        let rest = &body[indent..];
        let final_cursor = lo == hi && hi == count && offset + len == count && !line.ends_with('\n');
        if ((offset <= last && lo < offset + len) || final_cursor) && !rest.trim().is_empty() {
            let at = offset + indent;
            match action {
                Action::Comment => edits.push((at, 0, "# ")),
                Action::Uncomment => {
                    if rest.starts_with('#') {
                        edits.push((at, if rest.starts_with("# ") { 2 } else { 1 }, ""));
                    }
                }
            }
        }
        offset += len;
    }
    // A terminal newline creates an empty final line. It is intentionally skipped.
    let mut result = String::with_capacity(source.len());
    let mut next = 0;
    let chars: Vec<char> = source.chars().collect();
    for &(at, remove, insert) in &edits {
        result.extend(chars[next..at].iter().copied());
        result.push_str(insert);
        next = at + remove;
    }
    result.extend(chars[next..].iter().copied());
    if result.len() > MAX_SOURCE { return Err("Comment edit exceeds 64 KiB"); }
    Ok(Edit { source: result, anchor: remap(anchor, &edits), cursor: remap(cursor, &edits) })
}

fn remap(index: usize, edits: &[(usize, usize, &str)]) -> usize {
    let mut delta = 0isize;
    for &(at, remove, insert) in edits {
        if at > index { break; }
        let inserted = insert.chars().count();
        if index < at + remove { return (at as isize + delta + inserted as isize) as usize; }
        delta += inserted as isize - remove as isize;
    }
    (index as isize + delta) as usize
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversible_mixed_indentation_unicode_and_crlf() {
        let s = "    café()\r\n\t# existing\r\n\r\nlast()";
        let e = transform(s, s.chars().count(), 0, Action::Comment).unwrap();
        assert_eq!(e.source, "    # café()\r\n\t# # existing\r\n\r\n# last()");
        assert!(e.anchor > e.cursor);
        let back = transform(&e.source, e.anchor, e.cursor, Action::Uncomment).unwrap();
        assert_eq!(back.source, s);
    }
    #[test]
    fn selection_boundary_and_current_line() {
        let s = "one\ntwo\nthree\n";
        let e = transform(s, 0, 4, Action::Comment).unwrap();
        assert_eq!(e.source, "# one\ntwo\nthree\n");
        assert_eq!((e.anchor, e.cursor), (2, 6));
        let e = transform(s, 5, 5, Action::Comment).unwrap();
        assert_eq!(e.source, "one\n# two\nthree\n");
        assert_eq!(e.cursor, 7);
        let e = transform(s, 14, 14, Action::Comment).unwrap();
        assert_eq!(e.source, s);
        assert_eq!(transform("last",4,4,Action::Comment).unwrap().source,"# last");
    }
    #[test]
    fn explicit_layers_and_manual_comments() {
        let s = "# region Helpers\n\t#old\n  \ncode";
        let e = transform(s, 0, s.chars().count(), Action::Uncomment).unwrap();
        assert_eq!(e.source, "region Helpers\n\told\n  \ncode");
        let s = "x";
        let one = transform(s, 0, 0, Action::Comment).unwrap();
        let two = transform(&one.source, one.anchor, one.cursor, Action::Comment).unwrap();
        assert_eq!(two.source, "# # x");
        assert_eq!(transform(&two.source, two.anchor, two.cursor, Action::Uncomment).unwrap().source, one.source);
    }
    #[test]
    fn invalid_selection_and_growth_refused() {
        assert!(transform("é", 2, 0, Action::Comment).is_err());
        assert!(transform(&"a".repeat(MAX_SOURCE), 0, 0, Action::Comment).is_err());
        assert_eq!(transform("", 0, 0, Action::Uncomment).unwrap().source, "");
    }
    #[test]
    fn actual_workspace_revision_and_ai_origin_unchanged() {
        use crate::workspace::Workspace;
        let mut w=Workspace::default();
        w.set_source("first",0,false).unwrap();
        w.new_tab().unwrap();
        w.set_source("model = Box(1,2,3)",w.revision(),false).unwrap();
        w.mark_ai_origin();
        let rev=w.revision();
        let e=transform(w.source(),0,0,Action::Comment).unwrap();
        w.set_source(&e.source,rev,true).unwrap();
        assert!(w.dirty() && w.ai_origin() && !w.can_build());
        assert_eq!(w.revision(),rev+1);
        w.select(1).unwrap();
        assert_eq!(w.source(),"first");
    }
}

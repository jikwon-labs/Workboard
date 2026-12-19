// Comments on a doc's text (reactions to the doc are `Doc::reactions`).
//
// Someone drags over some of a doc's text and comments on it: the comment
// keeps the text dragged over (`quote`) and where it started (`at`), and the
// stretch shows highlighted and underlined until the comment is deleted. As
// the doc is edited the stretch is found again by its text (`anchor`), the
// copy nearest where it was; once that text is gone the comment stays in the
// doc's list of comments with its quote.
//
// Replies sit in the same list as the comment they answer (`reply_to`), so
// every comment and reply is an item of the doc with its own id: two people
// replying at once both keep theirs, and someone who may only comment in a
// space may add and delete their own (server/src/spaces.rs).

use super::*;

/// The most a quote keeps of the text dragged over, in characters.
pub const DOC_QUOTE_MAX: usize = 2000;

/// A comment on a stretch of a doc's text, or a reply under one.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DocComment {
    pub id: u64,
    pub author: u64,
    /// The text dragged over, as the body had it then (its Markdown marks
    /// included). Empty in a reply.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
    /// Where `quote` started in the body then, in characters (Unicode
    /// scalar values): of several copies of the quote, the nearest is the one.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub at: usize,
    pub text: String,
    /// When it was written (seconds).
    pub ts: i64,
    /// The comment this one answers; None for a comment on the text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<u64>,
    /// When its writer last changed its text (seconds); None if never.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<i64>,
    /// The people it @mentions (`mentioned_ids`), told of it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mentions: Vec<u64>,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

/// Where `quote` sits in `body` now, as a range of characters: the copy
/// whose start is nearest `at` (the earlier of two as near). None when the
/// quote is empty or no longer in the body.
pub fn doc_anchor(body: &str, quote: &str, at: usize) -> Option<(usize, usize)> {
    if quote.is_empty() {
        return None;
    }
    let qlen = quote.chars().count();
    let mut best: Option<usize> = None;
    let mut ci = 0usize;
    for (bi, _) in body.char_indices() {
        if body[bi..].starts_with(quote) {
            let nearer = best.is_none_or(|b| ci.abs_diff(at) < b.abs_diff(at));
            if nearer {
                best = Some(ci);
            }
            if ci >= at {
                // later copies are only further away
                break;
            }
        }
        ci += 1;
    }
    best.map(|s| (s, s + qlen))
}

impl Doc {
    /// The comments on its text (not the replies), oldest first.
    pub fn comment_threads(&self) -> Vec<&DocComment> {
        let mut v: Vec<&DocComment> = self
            .comments
            .iter()
            .filter(|c| c.reply_to.is_none())
            .collect();
        v.sort_by_key(|c| (c.ts, c.id));
        v
    }

    /// The replies under comment `id`, oldest first.
    pub fn comment_replies(&self, id: u64) -> Vec<&DocComment> {
        let mut v: Vec<&DocComment> = self
            .comments
            .iter()
            .filter(|c| c.reply_to == Some(id))
            .collect();
        v.sort_by_key(|c| (c.ts, c.id));
        v
    }

    /// Where each comment's stretch is in the body now (see `doc_anchor`),
    /// oldest comment first; comments whose text is gone are left out.
    pub fn comment_marks(&self) -> Vec<(u64, usize, usize)> {
        self.comment_threads()
            .into_iter()
            .filter_map(|c| doc_anchor(&self.body, &c.quote, c.at).map(|(a, b)| (c.id, a, b)))
            .collect()
    }

    /// Takes away comment `id` and the replies under it.
    pub fn remove_comment(&mut self, id: u64) {
        self.comments
            .retain(|c| c.id != id && c.reply_to != Some(id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quote_is_found_again_nearest_where_it_was() {
        let body = "one two one two one";
        assert_eq!(doc_anchor(body, "one", 0), Some((0, 3)));
        assert_eq!(doc_anchor(body, "one", 9), Some((8, 11)));
        assert_eq!(doc_anchor(body, "one", 30), Some((16, 19)));
        // text added before it moves it along
        assert_eq!(
            doc_anchor(&format!("Hi. {}", body), "two", 4),
            Some((8, 11))
        );
        assert_eq!(doc_anchor(body, "three", 0), None);
        assert_eq!(doc_anchor(body, "", 0), None);
        // counted in characters, not bytes
        assert_eq!(doc_anchor("가나다 라마", "라마", 4), Some((4, 6)));
    }

    #[test]
    fn deleting_a_comment_takes_its_replies() {
        let c = |id, reply_to| DocComment {
            id,
            reply_to,
            ..Default::default()
        };
        let mut d: Doc =
            serde_json::from_str(r#"{"id":1,"title":"T","body":"","created":0,"updated":0}"#)
                .unwrap();
        d.comments = vec![c(1, None), c(2, Some(1)), c(3, None)];
        d.remove_comment(1);
        assert_eq!(d.comments.iter().map(|c| c.id).collect::<Vec<_>>(), vec![3]);
    }
}

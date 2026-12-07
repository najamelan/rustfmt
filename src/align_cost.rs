//! The cost and benefit of aligning lines: the input of every decision to align or not.
//!
//! Aligning adds spaces, which costs: more spaces cost more, and spaces cost more after short text
//! (20 spaces after `Err(e)` are worse than after a long pattern). It gains aligned lines, and more
//! when the lines have the same form (only names and literals differ): there is less risk that
//! unrelated things look related.
//!
//! Each rule that aligns measures a `Cost` and asks its own `Rule` whether to go ahead, so the
//! threshold of every rule can be tuned on its own as examples come up. Rules with the same values
//! today stay separate for that reason.

/// What aligning some lines costs and gains.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cost {
    /// The most spaces added in one place.
    pub(crate) spaces: usize,
    /// The width of the narrowest text that gets padded.
    pub(crate) narrowest: usize,
    /// The lines have the same form: only names and literals differ.
    pub(crate) same_form: bool,
}

impl Cost {
    /// Padding texts of these widths to the widest.
    pub(crate) fn of(widths: impl IntoIterator<Item = usize>) -> Cost {
        let (lo, hi) = widths
            .into_iter()
            .fold((usize::MAX, 0), |(lo, hi), w| (lo.min(w), hi.max(w)));
        let lo = lo.min(hi);
        Cost {
            spaces: hi - lo,
            narrowest: lo,
            same_form: false,
        }
    }

    /// Adding `spaces` spaces in one place.
    pub(crate) fn spaces(spaces: usize) -> Cost {
        Cost {
            spaces,
            narrowest: usize::MAX,
            same_form: false,
        }
    }

    pub(crate) fn same_form(self, same_form: bool) -> Cost {
        Cost { same_form, ..self }
    }
}

/// The threshold of one rule.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rule {
    /// At most this many spaces in one place.
    pub(crate) max_spaces: usize,
    /// At most this many spaces for each character of the narrowest text, beyond `cheap`.
    pub(crate) per_char: Option<usize>,
    /// Spaces that cost nothing, whatever the text.
    pub(crate) cheap: usize,
    /// Lines of the same form are worth `per_char` being exceeded.
    pub(crate) same_form_pays: bool,
    /// Lines of the same form are worth this many spaces in one place, more than `max_spaces`.
    pub(crate) same_form_max: Option<usize>,
}

/// Spaces this few cost nothing.
pub(crate) const CHEAP: usize = 3;

impl Rule {
    const fn max(max_spaces: usize) -> Rule {
        Rule {
            max_spaces,
            per_char: None,
            cheap: CHEAP,
            same_form_pays: false,
            same_form_max: None,
        }
    }

    pub(crate) fn accepts(&self, cost: Cost) -> bool {
        let relative = |p: usize| {
            cost.spaces <= self.cheap + p.saturating_mul(cost.narrowest)
                || (self.same_form_pays && cost.same_form)
        };
        let max = match self.same_form_max {
            Some(m) if cost.same_form => m,
            _ => self.max_spaces,
        };
        cost.spaces <= max && self.per_char.map_or(true, relative)
    }
}

/// Lines with the same first `=`, `:` or `=>` aligned on it (STYLE.md §5, anchor alignment).
pub(crate) const ANCHOR: Rule = Rule::max(24);

/// Match arms aligned on `=>`. Aligned `=>` are worth much (decided): within `max_spaces` a short
/// pattern is padded however short it is, `_                       => unreachable!()` (corpus).
/// Not relative to the narrowest pattern, which kept those out.
pub(crate) const ARM: Rule = Rule::max(24);

/// The terminators (` ,` ` ;` ` )`) at the end of aligned lines, in groups:
/// the trailing comma of match arms, `)` of attributes, commas aligned again after the anchors
/// moved them, `;` of `mod` and `use` items, the bodies of match arms in columns.
pub(crate) const ARM_COMMAS: Rule = Rule::max(64);
pub(crate) const ATTR_CLOSERS: Rule = Rule::max(64);
pub(crate) const REALIGNED_COMMAS: Rule = Rule::max(64);
pub(crate) const ITEM_SEMICOLONS: Rule = Rule::max(64);
pub(crate) const ARM_BODIES: Rule = Rule::max(64);

/// The `;` of a group of `let` statements whose `=` are aligned.
pub(crate) const LET_SEMICOLONS: Rule = Rule::max(24);

/// Columns inside lines: `,` and closing delimiters of calls with the same shape.
pub(crate) const COLUMN: Rule = Rule::max(25);

/// Closing delimiters that end the line, in column alignment. Lines that all call the same
/// function or method are worth more (decided): 85 spaces to align the `);` of
/// `n.set_inner_text( &format!("{}: ", nick) … );` with two other `set_inner_text` lines.
pub(crate) const COLUMN_TERMINATOR: Rule = Rule {
    same_form_max: Some(100),
    ..Rule::max(65)
};

/// The common trailing call of aligned lines in its own column: `pid   .parse().ok()? ,`.
pub(crate) const COMMON_CALL: Rule = Rule::max(24);

/// The receivers of calls of the same method, padded so the `.` lines up: `upgraded .push(` /
/// `installed.push(` (decided). Worth less than the `=>` of match arms, a higher level structure
/// (decided), so it gets a lower threshold.
pub(crate) const RECEIVERS: Rule = Rule::max(12);

/// The method names of a chain padded so their `(` align: `.status(` / `.body  (`.
pub(crate) const CHAIN_NAMES: Rule = Rule::max(24);

/// The closing `)` of a chain's calls: the widest call joins when it moves the others by at most
/// this much each (decided: many lines moved for one is a high cost).
pub(crate) const CHAIN_CLOSER_OUTLIER: Rule = Rule::max(CHEAP);

/// The closing `)` of a chain's calls: a line far left of the column keeps its own.
pub(crate) const CHAIN_CLOSER: Rule = Rule::max(25);

/// Struct literal names aligned: `Sum   {` / `SumIn {`.
pub(crate) const STRUCT_NAMES: Rule = Rule::max(25);

/// The names of attributes, so their `(` line up.
pub(crate) const ATTR_NAMES: Rule = Rule::max(24);

/// `let` tuple patterns aligned: only when they get at most this much wider (decided).
pub(crate) const LET_TUPLES: Rule = Rule::max(CHEAP);

/// The paths of one-line `mod` and `use` items: `use call :: { Call } ;`.
pub(crate) const ITEM_PATHS: Rule = Rule::max(24);

/// The operators of comparisons in a `&&` / `||` chain.
pub(crate) const COMPARISONS: Rule = Rule::max(24);

/// The `:` of bounds in a `where` clause.
pub(crate) const WHERE_BOUNDS: Rule = Rule::max(19);

/// The paths of a `use` block.
pub(crate) const USE_PATHS: Rule = Rule::max(24);

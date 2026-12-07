# Structural formatting: requirements

Status: **draft**.

- **Tests:** `tests/structural_formatting/target/*.rs` must come out of rustfmt unchanged;
  `tests/structural_formatting/source/*.rs` must format to the file of the same name in `target/`.
  Config: `tests/config/structural_formatting.toml` (`style/rustfmt.toml` links to it).
  Run: `cargo test --lib structural_formatting_tests`
- **Corpus:** `style/fmtdiff.sh` counts the lines rustfmt would change in the real crates
  (print-only, never writes). Derived from `thespis` (iface, impl, remote), `pharos`, `ws_stream_tungstenite`
and `async_executors` (~34k lines). Counts are rough grep counts over that corpus.

Legend: ✅ confirmed by author · 👀 observed, consistent · ❓ observed, inconsistent: needs a decision

## Guiding principle

**Formatting reflects the structure of the code, for readability.** Related things are visually grouped,
separate units are visually separated, and lines with the same structure line up so that the
differences between them stand out.

**Symbols that define structure go at the start of a line**, where they are visible, rather than at
the end: `->`, `where`, `.method()`, `=>` … when a line is broken, it is broken *before* them.

The fork serves the author's crates and their contributors, so the formatter can be fully tailored
to this style: rules don't need to be generic options that upstream would accept.

---

## 1. Indentation

- ✅ Smart tabs: tabs for indentation, spaces for alignment (see §5). Corpus: 17 323 lines tabs vs
  22 spaces. Lines are only aligned with lines indented with the same tabs, so the alignment holds
  at any tab width; a reader's tab width is their own choice.
- ✅ The tab width (`tab_spaces = 3`, the author's editor setting) only counts for the line width
  limits (§8).

## 2. Braces

- 👀 Opening brace on its own line for items, functions, impls, blocks, control flow and struct
  literals (3 092 vs 1).

  ```rust
  impl<A> fmt::Debug for Addr<A>
  {
  	fn fmt( &self, f: &mut fmt::Formatter<'_> ) -> fmt::Result
  	{
  ```
- 👀 `else` on its own line, separated from the closing brace of the `if` by a blank line (31 vs 1):

  ```rust
  	if !observer.is_closed()
  	{
  		count += 1;
  	}

  	else
  	{
  ```
- ✅ No comma after a match arm with a block body: `}` not `},` (corpus 166 vs 6).
- ✅ A match arm whose body is a single expression (no `;`) has no block: `Err(e) => Err(e),`,
  unless the body takes several lines: then it goes in a block (decided; `match_arm_multi_line_block`).
- ✅ Except a body that is only a `match`: it stays on the arm line, saving a block and a level of
  indentation, like `|evt| match evt` in a closure. Not when the pattern and the matched
  expression together have more than 10 components (decided). The same for an `if` without
  `else`; an `if`/`else` goes in a block, as its `else` at the arm's indentation would read like
  another arm (decided):

  ```rust
  Poll::Ready(p) => match p
  {
     Ok(_)  => Poll::Ready( Ok(()) ) ,
     Err(e) => Poll::Ready( Err(e) ) ,
  }
  ```
- ✅ Consecutive one-line arms have their commas aligned, ` ,`, like the commas after struct
  fields, even when their bodies differ: at most 65 spaces before a comma, at most 25 elsewhere in
  the line. The last arm of a match has a comma only when it is aligned with others (decided;
  `match_arm_commas_aligned`). A trailing `//` comment is not part of the arm: the commas are
  aligned without it, and it stays after the comma, also on the last arm (decided).
- ✅ **One-line blocks.** Function bodies and loops are never on one line. Any other block with a
  single statement goes on one line when the statement is simple: at most 3 *parts*, and the line
  fits in 120 columns. Otherwise it is spread over several lines. An `if` goes on one line with
  its block only when its condition has at most 50 characters (decided; the longest in the corpus
  is 45, `(self.div.scroll_top() - max_scroll).abs() < 3`).
  Parts: each path, literal, call, method call, field access, operator, `?`, `.await`, macro call,
  `return`, `break`, `continue` counts 1 (a method name or path segments don't count separately).
  `break;` 1, `call.await` 2, `count += 1;` 3, `Err( e )` 3 → one line;
  `self.closed = true;` 4, `return Err( ErrorKind::Closed.into() );` 5 → several lines.
  Otherwise each branch of an `if`/`else` chain is judged on its own: `if !closed { count += 1; }`
  followed by a multi-line `else` is fine.
- ✅ An `if`/`else` chain whose branches each hold one value (no `;`) goes on one line per branch,
  without blank line before `else`, the `{`, the `}` and the shared parts aligned, when every line
  fits in 120 columns and has at most 5 components, or the branches align: the same calls with as
  many arguments, down to the parts that differ (decided; corpus: all 8 such pairs one line, the 3
  others opened). Otherwise all branches open, never a mix. An `if`/`else` that is the value of
  its block counts as a statement here, also in edition 2024, so it never goes on one line. A
  closure whose body is an `if`/`else` gets a block for it: `move ||` / `{` / `if …` / `else …` /
  `};`, unless the closure is in a line that aligns with its neighbours (decided). Elsewhere a value
  `if`/`else` (after `=`, in an argument, a field or a match arm) stays on one line:

  ```rust
  if tx.is_closed() { Poll::Ready( Err( ErrorKind::Closed.into() ) ) }
  else              { Poll::Ready( Ok ( ()                       ) ) }

  if self.is_dark() { self.invert() }
  else              { self          }
  ```

  Opened: statements (`self.observers[i] = Some( sender );`), and `write!( f, "{}: id={}", … )` /
  `write!( f, "{}: id={}, name={}", …, … )`, long and with different argument counts.
- ✅ A block in a statement of more than 5 *components* goes on several lines, also a simple one
  (decided): `exec.spawn( async` / `{` / `println!( "…" );` / blank / `}).expect( "spawn task" );`.
  Components: each path segment, method, field, `.await`, macro name and literal counts 1, and an
  `async` block or a closure 1 more than what it holds (corpus: 11 places change).
- ✅ Alignment takes precedence over these splits (decided): a line that can align with its
  neighbours stays one line while it fits in 120 columns, both for the blocks above and for chains
  (§5). Such lines: `let`s in a row, statements of the same kind that make the same call or are
  alike (as for blank lines, §4), and the fields of a struct literal with at least 2 fields.
- ✅ Exception: consecutive lines with a similar structure form a group; a group stays one line per
  element and is aligned even when an isolated line would be split (see §5):

  ```rust
  	if msg.remote { self.pharos.send( PeerEvent::ClosedByRemote ).await.expect( "pharos not closed" ) }
  	else          { self.pharos.send( PeerEvent::Closed         ).await.expect( "pharos not closed" ) }
  ```
- 👀 Short single-statement blocks may stay on one line: `if seen_size == 0 { return Poll::Ready(Ok(0)); }`
- 👀 Struct literal brace on its own line: `Self\n{\n\tinner: …,\n}`; but `Self{ inner }` for a short one.
- ✅ An array on several lines that is a value (after `=`, `=>`, `return`) or the arguments of a
  macro (`vec!`) has its `[` on a line of its own, like a struct literal's brace (decided; corpus
  `chat_client.bak`: `let list = vec!` / `[`). Not the argument of a call: `call( [` stays. A `&`
  before it goes along: `pub const BUILT_IN: &[BuiltIn] =` / `&[` (decided).
- ✅ In an array, an item on several lines has a blank line before and after it, so the items stand
  apart, like multi-line match arms (decided): `BuiltIn { … },` / blank line / `BuiltIn { … },`.
  Items on one line stay together.
- ✅ When fields of a struct have attributes, each field on several lines, with its attributes, has
  a blank line before and after it (decided): `#[ serde( default ) ]` / `when: …,` / blank line /
  `#[ serde( default ) ]` / `check: …,`. Doc comments alone do not count.
- 👀 A call whose last argument is a struct literal or block: `Ok( Self\n{ … })`, `exec.block_on( async\n{ … });`
- ✅ A call broken over several lines puts `(` on its own line under the start of the statement,
  one argument per line, commas aligned (` ,`), and a trailing comma unless there is only one
  argument (corpus: 70 vs 0 for `foo(` at the end of a line):

  ```rust
  	Box::new( future::ok
  	(
  		Response::builder()
  ```
- ✅ A call or macro call with **at least 4 arguments that take at least 57 characters together** (on
  one line, spaces collapsed) is split that way even when it fits: many long arguments make it hard
  to see where each starts (decided; calibrated on the corpus, examples reviewed by the user).
  Not applied to a call that is itself an argument of a call: `t.set_inner_text( &format!( … ) );`.
  `write!\n(\n\tf ,\n\t"…" ,\n)`. Format-like macros (`std`, `log`, `tracing`) get the trailing
  comma; other macros keep what is written, as a comma may not be accepted.
- ✅ The output doesn't depend on whether a call was written on one line or split (no keeping).
- ✅ Attribute lists that don't fit on one line use the same form, and close tight with `)]`
  (corpus 6 vs 0):

  ```rust
  #![ warn
  (
  	anonymous_parameters          ,
  	missing_copy_implementations  ,
  )]
  ```
  They are split only for width, not by the 4-argument rule (`attr_fn_like_width = 120`).
- ✅ An empty match arm stays on one line: `"Quiet" => {}`.
- ✅ A struct definition goes one field per line (decided, no keeping; 102 of 115 in the
  corpus). `one_line_struct_def` is off. Except next to a struct with the same attributes: then
  both go on one line when they fit, with their attribute, and are aligned (decided: alignment
  wins over splitting; `one_line_like_structs`):

  ```rust
  #[ derive( Actor ) ] struct Sum   { total: u64, inner: Addr<SumIn> }
  #[ derive( Actor ) ] struct SumIn { count: u64                     }
  ```
  It counts as a one-line item for blank lines (§4). A tuple struct among them has its name padded
  too, so `(` and `{` start in the same column (decided):

  ```rust
  #[ derive( Serialize, Deserialize, Debug, Clone ) ] pub struct NewChatMsg( pub String );
  #[ derive( Serialize, Deserialize, Debug, Clone ) ] pub struct SetNick   { pub nick: String }
  ```
- ✅ A short function goes on one line next to a function with the same signature apart from its
  name, and those lines are aligned (decided: alignment wins over splitting; `one_line_like_fns`).
  Short: a body of one statement of at most 10 components. Alone it is split as usual:

  ```rust
  async fn bob  ( conn: Endpoint ) { subscriber( conn, "Bob"   ).await; }
  async fn alice( conn: Endpoint ) { subscriber( conn, "Alice" ).await; }
  ```
- ✅ A trait impl whose only item is a plain `type X = …;` goes on one line when the item next to
  it is an impl of the same trait and type, and those lines are aligned (§5). Alone it is split
  as usual. Source blank lines do not count: neighbours in the item list form one group with no
  blank line between them (decided; corpus 96 one-line vs 10 split; `one_line_type_impls`):

  ```rust
  impl Message for Join       { type Return = Result< Welcome, ChatErr > ; }
  impl Message for SetNick    { type Return = Result< ()     , ChatErr > ; }
  impl Message for NewChatMsg { type Return = ()                         ; }
  ```

  All tokens that correspond between aligned lines are aligned, the `;` like a `,` or a closing
  delimiter (decided). Inside a list, runs of items with the same structure are aligned on their
  own, like lines.
- ✅ A function whose body is only an async block, plain or pinned (`Box::pin( async move { … } )`,
  `async move { … }.boxed()`), opens it on the signature line and closes both on one line
  (decided; corpus 34 vs 3; `fn_async_body_same_line`). The pinning is boilerplate for async
  traits; the block holds what the function does, and it loses a level of indentation:

  ```rust
  fn handle( &mut self, msg: Add ) -> Return<'_, ()> { Box::pin( async move
  {
     self.count += msg.0;
  })}
  ```

  Losing a level of indentation, like being able to align lines, counts in favour of a layout.
- ✅ A chain on a closing brace starts on that line, as many calls as fit: `}.boxed()`,
  `}).expect( "spawn task" );` (corpus 45 vs 0).
- ✅ A plain root (`exec`, `self.exec`, `AsyncStd`) keeps a first call whose last argument is a
  block (an async block, or a closure formatted with a block) on its line, and the chain goes on
  after the closing brace: `exec.spawn( async` / `{ … }).expect( "spawn task" );`. A vertical chain
  (`exec` / blank / `.spawn( async` …) would indent the whole block once more and gain nothing
  (decided). Not when the root is itself a call: `write_atomic( … )` / blank / `.with_context( … )`.

- ✅ An empty body is never expanded: `{}` on the line of its header, for functions (also with a
  `where` clause), traits, structs, enums, modules, loops and `if`/`else` (decided). A header
  continued on deeper lines, like a trait's long bounds, gets it on its last line (decided,
  `PeerExec`). A blank line separates a trait header ending in `:` from its bounds below, like
  the one before a `where` clause (decided). After a `where` clause on several lines it goes on its own line, `{}`; a `where`
  that stock writes at the end of the header (`for T where` / `T: …`) gets that layout too. An empty async body stays on the
  signature line: `fn started( &mut self ) -> Return<'_, ()> { Box::pin( async {} ) }`.

## 3. Spacing inside delimiters

- ✅ Spaces inside parentheses of calls and function signatures: `fn new( capacity: usize )`,
  `Vec::with_capacity( capacity )` (4 619 spaced vs 1 221 tight).
- ✅ **Exception: nested parentheses.** A nested call is tight, whatever its arguments, so it is
  clear which group each parenthesis belongs to (decided; the corpus mostly spaced calls with
  several arguments, 217 to 7): `addr.call( Add(10) )`, `exec.block_on( increment(4, exec.clone()) )`,
  `assert!( matches!(res, Err(ThesErr::MailboxClosed { .. })) )`. Only the outermost call is
  spaced. Through `&`, `?`, `.await` and method chains: `text.contains(&format!("{a}"))`.
- ✅ **Wrappers.** A call whose only argument is a call of a function or macro, with both names and
  their `(` in at most 11 characters (`Ok(Some(`, `cfg(all(`), is a wrapper: it is tight and the
  spaces go to the call inside, which holds the content (decided): `Ok(Some( "not tight" ))`,
  `Some(Err( WireErr::from(e) ))`. Wrappers chain: `Ok(Some(Err( x )))`. A method is not a
  wrapper: `x.push( format!("…") )`. Longer pairs are not: `Some( Box::new(rx) )`. Nor a macro
  around a call or a call around a macro (decided): `assert!( m("uploads", "uploads") )`.
- ✅ Visibility stays tight: `pub(crate)`, `pub(super)`.
- ✅ Everywhere else, spaces, apart from the nested exception above: `Ok( x )`, `Err( e ) =>`,
  `if let Some( observer ) = opt`, `struct Add( usize );`,
  `Duration::from_millis( 1 )`. Tight occurrences in the corpus are inconsistencies.
- ✅ Tuples of several items are tight, in every position: `let (a, b) =`, `for (i, opt) in …`,
  `|(addr, mb)|`, `-> (A, B)` (corpus 432 tight vs 38 spaced). Spaced when an item has delimiters
  of its own: `( Box::new(trans_a), 64 )`. Tuples at the top of a match arm pattern are always
  spaced, like their aligned neighbours (decided): `( &Method::GET, "/" ) =>`.
- ✅ A single argument of at most 3 characters (identifier or literal) is tight: `Err(e)`,
  `Some(i)`, `push(i)`, `Ok(sum)`, `with_capacity(10)`, `Ok(())`. Longer: `Some( observer )`.
- ✅ Generic brackets: tight around a one-word type (`Rc<LocalSet>`, `Arc<ActorInfo>`,
  `Result<Self, Runtime>`). Spaces set off *our* type from the wrappers around it.
  Precise rule: the bracket that directly contains a generic type whose own arguments are one-word
  gets spaces; brackets outside it stay tight:
  `Vec<Option< Sender<Event> >>`, `Poll< io::Result<usize> >`, `HashMap< String, Vec<u8> >`,
  `Arc<Mutex< HashMap<String, Vec<u8>> >>`, `Arc< Mutex<StrongCount> >`.
  Inside a spaced generic list, the generic lists are tight, like nested parentheses (decided,
  `listen_request_results`): `NurseryStream< Result<Response<Wf>, PeerErr> >`, not
  `NurseryStream< Result< Response<Wf>, PeerErr > >`. Except around a qualified path, which keeps
  `<<` apart (`Result< <M as Message>::Return, … >`), and around a trait object
  (`Arc< dyn SpawnHandle<…> + Send >`).
  Equivalently: a `< >` is spaced when one of its arguments is a generic type that is not just a
  wrapper (a wrapper has a single argument that is itself generic, like `Option<Sender<Event>>`).
  A `dyn` or `impl` trait object counts as a generic type when one of its traits has generic
  arguments, and is not a wrapper when it has more than one bound (decided):
  `Box<dyn Error>`, `Box< dyn Future<Output = ()> + Send >`, `Vec<Box< dyn Relay<Wf> >>`. So does
  a closure trait with arguments, a return type or another bound (decided; corpus 14 of 16):
  `Box< dyn FnOnce() -> R + Send >`, but `Box<dyn Fn()>`. Lines aligned with each other whose
  right sides start alike space the generic brackets of that common start alike, so the start
  keeps lining up: `Box< dyn FnOnce() -> R + Send >` / `Box< dyn Fn() >` (decided). When
  alignment spaces the brackets of a generic that another one only wraps, the wrapper's brackets
  go tight, as with nested parentheses: `Into<Option< ServiceID >>` / `Into<Option< ConnID    >>`,
  never `> >` (decided). The
  parameters of a closure trait stay tight: `FnMut(&Event)`, nested as they usually are.
- ✅ Attributes with spaces: `#[ derive( Debug, Clone ) ]` (658 vs 197 tight). The ≤3-character rule applies
  here too: `#[ test ]`, `#[ async_fn ]`, `#[ async_std::test ]`, `cfg( test )`, but `#[foo]`. A wrapper whose
  only argument is a list stays tight: `doc(cfg( feature = "x" ))`.
- 👀 Inside slices: `&[ IoSlice<'_> ]`, but `&[u8]`, `&buf[..buffer_size]`.
- ✅ `use` statements: see §9. Braces in `use` always have inner spaces.
- ✅ Struct literals, struct patterns and struct definitions: a space before the brace, the same
  everywhere: `Self { rx, info, strong }`, `struct MyActor` / `{` (decided; the corpus has
  282 tight vs 148 spaced for literals, but 15 vs 1 spaced for one-line definitions). When the
  fields take several lines, the opening brace goes on its own line (`Self` / `{`, 38 vs 0).
- ✅ One line or one field per line (decided, no keeping): split with **2 fields or more and 6
  components or more**; a field counts 1 for its name plus the parts of its value, a shorthand
  field counts 1. Otherwise one line if it fits. Same for struct patterns.
  `ChatMsg { time: time as f64, sid, txt }` (5) and `Self { inner: None, kind }` (3) stay on one
  line; `ChatMsgIn { sid: self.id, txt: msg.0 }` (6) is split, with aligned commas. Blank lines
  and comments on their own lines between the fields end a group of aligned commas, as elsewhere
  (decided, `Peer::new`); a comment after a field on its line leaves the commas as they are.
- ✅ Similar consecutive one-line literals align, also across different names. The `;` after them
  gets a space only when it lines up with a shorter line (below):
  `let sum    = Sum   { total: 5, inner: sum_in_addr };`
  `let sum_in = SumIn { count: 0                     };`

## 4. Blank lines (vertical structure)

Fixed rules (✅):

| Where | Blank lines |
|---|---|
| Between top-level items (impls, structs, functions…) | 3 between an item whose body has 12 lines or more between `{` and `}`, blank lines included, and another item with a body; else 2 (decided: 3 looks bad around small functions, and it is there to keep blocks apart, so a one-line item like `type Error = E;` or a `const` next to a long body gets 2) |
| After the file's leading comment (decided; corpus: 46 of 50 attached) | 0: it sticks to the code |
| After the crate's inner attributes (`#![ forbid( … ) ]`) (decided; corpus 25 of 43) | 1 |
| Around an item or a function of a trait whose code is one line, apart from its doc comments and attributes: no body (decided) | 2, also next to a long body |
| Between the `mod x;` lines and the `use` statements (decided; corpus 40 of 49) | 1 |
| After the imports (`use` or `mod x;`), before the first item (decided; corpus mostly 2) | 2, but 3 before an `impl`, a `trait`, a function or a module with a body of 12 lines or more |
| Between methods in an impl | 3 between a method whose body has 12 lines or more and another method with a body, else 2 |
| Before and after a block statement (`if`/`else`, `match`, loops…) | 2 |
| Before and after any statement with a blank line in it (`let x =` / blank / value, a chain's root / blank / calls, a closure body with a blank line, the blank line before `).expect( … )` or `}).await`), so it reads as one unit | 2 |
| Before either of these two kinds when it is the last statement of its block: nothing follows it to set it apart from (decided, `PubSub` `send_service`) | 1, unless what comes before it needs 2 (another block statement, an item) |
| Before and after a statement with a delimiter on a line of its own (`let err = X` / `{` / fields / `};`, an argument list laid out as a block) (decided) | 1 |
| After a group of 2 or more one-line `let` statements (no blank line between them), before another statement (decided; corpus 108 of 112, a single `let` is mixed: 356 vs 96) | 1 |
| Inside a sequence of statements | 0 or 1, by the rules below |
| Before a comment on its own line, also `///`, when code comes before it (not an opening bracket, `=`, `=>`, an attribute or another comment), also between match arms, fields and `use` entries (decided; corpus 263 of 265) | 1 |
| Between one-line items: an impl joins the one before it when it implements the same trait or is for the same type, other items when they are of the same kind (decided: `TokioIo` impls / blank / `YieldNow` impls) | 0 in a group, 1 between groups |

**The blank lines of the input are not read** (`normalize_input`, decided): the input is reduced to
its tokens and comments before formatting, so two inputs with the same code give the same output.
The rules decide every blank line. Code rustfmt does not format is kept as written: the bodies of
`macro_rules!` and of macros called with braces, items under `#[ rustfmt::skip ]`, and anything
rustfmt fails to format (a macro it cannot parse, an attribute that is not a meta item like
`#[ command( version = VERSION ) ]`, a statement whose comments it would lose): there the original
text is used, not the normalized one.

Between statements (decided on the corpus, 2 955 places where the author chose 0 or 1: the rules
agree with about three quarters; the author's `let` / blank / `let` splits are dropped, so lets
that can align do):
- `let` statements in a row stay together. When they align, `mut` has a column of its own:
  `let     client` / `let mut framed`.
- A group of `let`s is set apart from the code that follows (the fixed rule above); a single `let`
  too, as another kind (corpus 468 of 585).
- A log line on its own (`trace!`, `debug!`, `info!`, `warn!`, `error!`) sticks to the statement
  after it, and the blank line before it is the one that statement would have. 2 or more in a row
  stay together, with a blank line before and after the run (decided: lone log lines would be
  islands).
- No blank line before `return`, `break` or `continue` (corpus 22 of 23 after a log line), nor
  before the value that ends a block after an assignment: `self.count += 1;` / `self.count`
  (decided).
- Statements of different kinds are set apart: `let`, assignment, `assert!`, `print!`, log,
  another macro, a call with `?`, a call with `.await`, another expression, a one-line `if` /
  `match` / loop (corpus: mostly 75 to 100%).
- Statements of the same kind stay together when they make the same call (`n.set_inner_text( … )`
  / `m.set_inner_text( … )`) or are alike: a fifth of their names in common, or 80% the same form
  with names and strings left out. Otherwise they are set apart.

Edge cases (✅):
- At the start of a body (right after `{`): none, also when the first statement is a block
  (decided; corpus 15 had one). Inner attributes that start a body (`#![ allow( … ) ]`) are
  followed by exactly 1 (decided). Before the closing `}`, also `})}`: none (decided; corpus 2 032 vs
  86). Both override the 2 around blocks.
- Before a closing `}` or `)` with a method call on it (`}.boxed() }`, `}).await`,
  `}).expect( "…" )`, `}.instrument( span )`, a vertical argument list closed by
  `).expect( "…" )`): exactly 1 blank line, so the call stands out (decided; corpus 48 of 48 after
  a `}`; after a `)` the corpus had none, 3 of 3, the user chose the blank line for consistency).
- Closely related items (`impl PartialEq` then `impl Eq for X {}`): like any other items, 2 when both
  are small.
- `else` after a blank line (§2): 1.
- Match arms: 1 blank line before and after an arm with a block body (corpus: 48× 1, 32× 2, mixed
  even within one `match`), or any other arm on several lines, like a vertical or-pattern
  (decided). Between one-line arms: none (corpus 134× 0, 34× 1), but 1 before a comment.
- A comment directly above a block belongs to the block: the blank lines go above the comment.
- Items inside a function body (nested `fn`, `struct`…): 2 blank lines before and after, like blocks.
- 👀 Chained method calls with a blank line after the receiver (`formatting.md`):

  ```rust
  	Response::builder()

  		.status( StatusCode::NOT_FOUND )
  ```

## 5. Horizontal alignment

✅ Lines with similar structure are aligned so the common parts line up vertically.

- 👀 Struct fields and struct literals: align the `:` (no space before it on the longest name) and
  the trailing `,`:

  ```rust
  	observers : Vec<Option< Sender<Event> >>,
  	free_slots: Vec<usize>                  ,
  	closed    : bool                        ,
  ```
- 👀 Consecutive `let` statements: align `=`:
  `let c           = inner.get_config();` / `let buffer_size = …`
- 👀 Match arms: align `=>`, and align the arguments of the arm bodies if they have the same shape:

  ```rust
  	true  => write!( f, "{} ({})"    , self.inner.type_name(), self.id()              ) ,
  	false => write!( f, "{} ({}, {})", self.inner.type_name(), self.id(), self.name() ) ,
  ```
- ✅ Consecutive match arms whose bodies call the same function, method or macro stay on one line
  each, aligned, when the aligned lines fit in 150: alignment wins over `call_args_vertical` and
  over `max_width` (decided):

  ```rust
  	true  => write!( f, "Mailbox<{}> ~ id: {}"          , std::any::type_name::<A>(), &self.info.id                 ) ,
  	false => write!( f, "Mailbox<{}> ~ id: {}, name: {}", std::any::type_name::<A>(), &self.info.id, self.info.name ) ,
  ```
- ✅ A lone line after one blank line joins the aligned group before it when it has the same
  structure (the pattern of an arm, or the value after `=` or `:`) and fits in the group's
  columns: the group's own lines never move (decided). More blank lines, or a longer line, keep
  it apart:

  ```rust
  	( &Method::GET, "/big_file.html" ) => simple_file_send( INDEX ),

  	( &Method::GET, "/no_file.html"  ) =>
  ```
- ✅ Or-patterns in a match arm: always one alternative per line (corpus 4 of 4), padded to the same
  width, the `|` under the `>` of `=>` (`or_patterns_vertical`); that `=>` is never re-aligned
  with the arms around it (decided). Alternatives of the same shape
  are aligned in columns, and a leading `&` or `*` is right-aligned so the paths line up:

  ```rust
  	( &Method::GET, "/"              )  |
  	(  Method::GET, "/index.html"    )  |
  	( &Method::GET, "/big_file.html" ) =>
  ```
- ✅ The patterns of aligned arms are aligned in columns too, with variants of different names
  (unlike calls), but tight groups stay tight and unaligned (`Ok(sum) =>` / `Err(e)  =>`). When one
  of them is spaced, all are and they align, like other delimiters (decided): `Ok ( handle ) =>` /
  `Err( err    ) =>`. Tight groups with the same contents line up their `(` (decided):
  `Ok (_) =>` / `Err(_) =>`. The bodies
  of the arms align their calls of variants whatever the names, when the call is the whole body
  (decided): `Ok ( Response::Nothing            ) ,` / `Err( PeerErr::HandlerDead { ctx } ) ,`:

  ```rust
  	#[ cfg( feature = "async_std"    ) ] InnerBh::AsyncStd   ( handle ) => Pin::new( handle ).poll( _cx ) ,
  	#[ cfg( feature = "async_global" ) ] InnerBh::AsyncGlobal( task   ) => Pin::new( task   ).poll( _cx ) ,
  ```
- ✅ A chain with one call per line has a blank line between its root and its first call (decided;
  corpus 48 with, 33 without, no measurable pattern; `chain_blank_after_root`).
- ✅ Except a chain that is a call argument: there the argument list sets it apart, so its root and
  calls stay together. In a vertical argument list, such a chain has a blank line before it and
  one after it, unless it is the first or the last argument (decided). The statement then has a
  blank line in it, so it gets 2 around it (§4):

  ```rust
  assert_eq!
  (
     None,

     framed
        .next()
        .await
        .transpose()
        .expect( "receive on framed" ),
  );
  ```
- ✅ Method chains: align the `(` of consecutive calls: `.status( … )` / `.body  ( … )`. A call
  with empty `()` or another terminator ends the group (`.unwrap()`).
- ✅ A shorthand field counts for the `:` column of its neighbours: `buffer_size,` /
  `inner      : …` (corpus 6 aligned, 4 not; the vetted test aligns).
- 👀 Enum variants: `Runtime( Rc<Runtime> ) ,` / `Handle ( Handle      ) ,`
- 👀 `use` lists in columns:

  ```rust
  use
  {
  	crate        :: { SpawnHandle, LocalSpawnHandle, JoinHandle, BlockingHandle            } ,
  	std          :: { fmt, rc::Rc, future::Future, convert::TryFrom                        } ,
  ```
- 👀 Multi-line macro / call arguments: one per line, `,` aligned.
- 👀 `mod` declarations: `pub(crate) mod color        ;` (aligned `;`).
- 👀 Tuple patterns padded to align with a neighbour: `let (mut sink_a, _  ) = …`
- 👀 Trailing commas on the last element of a multi-line list, also aligned.
- ✅ **Cost and benefit of alignment.** Every decision to align or not weighs what aligning
  costs against what it gains (decided). Spaces are the cost: more spaces cost more, spaces after
  short text cost more than after long text, and a few spaces (3) cost nothing. Aligned lines are
  the gain, more so when they have the same form (only names and literals differ). The measure is
  shared (`src/align_cost.rs`), and each rule has its own threshold, so each can be tuned on its
  own as examples come up: anchors, match arms, terminators, columns, chain names and closers,
  `let` tuples and `;`, struct and attribute names, comparisons, `where` bounds, `use` paths. The
  limits named below are those thresholds.
- ✅ **Anchor alignment.** Consecutive lines whose first `=`, `:` or `=>` (the anchor) is the same
  are aligned on it, whatever the rest of the line looks like. This includes a `let` next to an
  assignment to an existing variable or field: whether they form one group is up to the author,
  who separates groups with a blank line; the formatter does not add one. Exception: no alignment
  when the parts before the anchor differ in width by 25 characters or more (decided; was 20, but
  a 21-space match arm was clearly better aligned). When a run must be split, the line at the split
  goes with the side whose neighbour is closer in width: the similar lines align and the outlier
  stands alone, not the other way round (decided).
  Match arms aligned on `=>` are worth much (decided): within that limit a short pattern is padded
  however short it is, `_                     => unreachable!( "wrong result " ) ,`. Spaces
  after short text cost more than after long text, but here the benefit outweighs it (corpus).
  Calibrated on the corpus (`style/similarity_lhs.py`): with the same anchor, 90% of the pairs are
  aligned, and whole-line similarity does not separate the rest.
- ✅ **Column alignment.** Further columns (`,` and closing delimiters inside calls, as in the
  `col.insert` example) are aligned only when the lines are similar: at least 55% of their tokens
  match, in order, by exact text. Calibrated on the corpus (`style/similarity_inner.py`): about 80%
  agreement. `use` lists in columns are always aligned (§9). Outside declarations, a delimiter is
  aligned only after the same call on every line (`col.insert(`, `write!(`), or in a method chain
  (`.status(` / `.body  (`): `Spawner::Runtime( … )` and `Some( … )` are not aligned. Empty `()`
  are never aligned.
- ✅ Calls with the same structure where only the name differs align like the same call (decided):
  as many arguments, a path one segment apart, on similar lines.
  `move |e| connect_submit( e, addr1.clone() );` / `move |e| connect_reset ( e, addr2.clone() );`.
  A closure that is the whole value of a `let`, without block or `if`, takes part. The same
  function on different types pads before the `::`, as before the `.` of a method:
  `AsyncGlobal::block_on( … )?;` / `AsyncStd   ::block_on( … )?;`.
- ✅ Declarations (struct fields, enum variants, `mod x;`) always align their columns and their
  trailing `,` / `;`, with a space before it on the longest line. This includes unit enum variants:
  `Start    ,` / `BlockOne ,` (decided; the corpus is split 4 to 3). After a statement, `;` stays
  against the closing delimiter: `col.insert( … ) );`.
- ✅ An aligned group may use up to 150 columns (§8); a group that would not fit is not aligned.
- ✅ In an aligned group, the delimiters that line up across lines take the same form on every line:
  if one of them needs spaces, they all get spaces, and the contents are padded so the closing
  delimiters line up. The ≤3-character rule (§3) only applies to lines that are not aligned.
- ✅ A call nested last in an aligned call, `) )`, is tight when the lines are padded, whatever its
  arguments, so the nesting shows (decided). On the longest line it is tight, the others pad inside
  it to its `)`, or after it when the call is the only thing that differs. Only the innermost call:
  `Some( format!( … ) )` keeps its spaces.

  ```rust
  	col.insert( "Address<Ping>", Box::new(addr1.clone_box()) );
  	col.insert( "Actor1"       , Box::new(addr1            ) );

  	None                        => installed.push( format!("{name} {version}"        ) ) ,
  	Some(old) if old != version => upgraded .push( format!("{name} {old} → {version}") ) ,
  ```
- ✅ Calls of the same method on different receivers are the same call: the receivers are padded so
  the `.` lines up, `upgraded .push(` / `installed.push(` (decided). This is worth less than the
  `=>` of match arms, a higher level structure (decided): its own threshold, `RECEIVERS`. Also for
  an argument that is the same field, method or `.await` on different receivers, the last one
  included: `request_handle.await );` / `other_handle  .await );` (decided: lines alike enough to
  align line up as many parts as they can). Not at the top of a line, where nothing after it
  lines up: `sum_in_thread.stop();` / `sum_thread.stop();` stay as they are.
- ✅ Lines that each are a call of the same function or method, with as many arguments, align
  their end of line even far away (decided): the benefit of the same structure on every line pays
  for the spaces. The calls inside keep their own width:

  ```rust
  	n.set_inner_text( &format!("{}: ", nick)                                                                     );
  	m.set_inner_text(  line                                                                                      );
  	t.set_inner_text( &format!("{:02}:{:02}:{:02} - ", time.get_hours(), time.get_minutes(), time.get_seconds()) );
  ```
- ✅ Alignment reaches only consecutive lines. A blank line means the code has a different structure
  and is not suited to being aligned.

- ✅ Column alignment: lines with the same structure have all their identical tokens aligned,
  including `<` and `>` of generics (`impl BoundsIn <Wf>` / `impl BoundsOut<Wf>`,
  `Into< Option<ConnID>    >`). Only consecutive lines with the same structure are aligned
  together. The names may differ (`Runtime( … )` / `Handle ( … )`, `Receiver< … >` / `Arc     < … >`),
  the form may not (`Addr<Self>` is not aligned with `impl BoundsIn<Wf>`). When tight and spaced
  generics are aligned, all become spaced (`Option< Duration       >`). A tight generic ending with
  another one is never split: `Vec<Option< Sender<Event> >>` keeps `>>` (decided). Alignment
  inserts at most 25 spaces in one place inside a line; a line that would need more is not aligned
  with the others. Parameters of a split signature are aligned like struct fields.
- ✅ A chain of `&&` or of `||` that takes 60 characters or more on one line goes one operand per
  line (decided). The operators stand left of the column where the chain starts, so the operands
  line up; comparisons among them are aligned on their operator. In an `if` the first operand gets
  the padding, and the body starts on a new line:

  ```rust
  	if    evt.code()      != "Enter"
  	   || evt.shift_key()
  	   || retries.count() >  MAX_RETRIES
  	{
  ```

  The corpus had 7 conditions: 1 split like this (`error.rs`), 5 short ones on one line.

  A leading `!`, `&` or `*` stands in a column of its own, like the `&` of or-patterns, so the
  operands line up (decided): `if    !self.closed` / `   &&  self.free_slots.is_empty()`. A chain
  in parentheses has its `(` and `)` on lines of their own, the operands one level in, and a call
  on it stays on the line of the `)`, with a blank line before it (decided):

  ```rust
  	(
  		   !value.is_empty()
  		&&  value.bytes().all( |b| b.is_ascii_digit() )

  	).then( || value.to_string() )
  ```
- ✅ In code the formatter does not parse (macro bodies), a `mut ` that fills the indentation of a
  parameter lines it up with the others (`→    msg     :` / `→mut ctx     :`), and a `where`
  clause written `where  S : Bound,` has its commas aligned and a `+` before a comma removed
  (decided, `service_map_macro.rs`).
- ✅ Argument lists share columns only when they have as many arguments, or when they call the
  same function or macro (decided): `.env( "PATH", PATH )` is not aligned with `.stdin( input )`,
  but `write!( f, "{} ({})"    , … )` is with `write!( f, "{} ({}, {})", …, … )` (corpus).
- ✅ Generics are aligned only when they have as many arguments, and so for the generics at the
  same place in them (decided): `NurseryStream< Result<…, PeerErr> >` does not align with
  `Addr< Peer<Wf> >`, but `Option< Arc<Semaphore> >` does with `Option< Duration       >`.
- ✅ In a list of `name: value ,` lines (struct literal fields, match arms), consecutive values that
  end with the same method call have that call in a column of its own, at most 25 spaces from the
  shortest receiver (decided, `err_ctx`): `addr.id()   .into() ,` / `addr.name() .into() ,`. Not
  in statements: `sum_thread.stop();`. When they end with the same chain of calls, the whole
  common chain goes in that column, with its `?` and `.await`: line up all identical components
  (decided): `pid   .parse().ok()? ,` / `start .parse().ok()? ,`.
- ✅ A binary operator with spaces around it (`|`, `&`, `+`, `==`, `&&`, …, not `<` `>` `=`) starts
  a column of its own, so lines that differ only in the operand before it line up the rest
  (decided): `DEFAULT_FILE | if exec { 0o110 } else { 0 } ,` / `ROOT_FILE    | if exec { 0o100 }
  else { 0 } ,`. A closure's `||` (`move || f()`) is not an operator.
- ✅ An arm whose body only ends with a block (`=> X | if a { 1 } else { 0 },`, `=> Err { ctx },`)
  is a one-line arm: its comma is aligned with the others. Only a block body (`=> {}`,
  `=> unsafe { … }`) has no comma to align (decided).
- ✅ Consecutive `let` statements whose `=` are aligned, when some of their `;` are aligned (` ;`),
  have all their `;` aligned (decided): `let f             = Fixture::new()        ;` /
  `let (notify, out) = notifier( &f, false ) ;`. Groups with no aligned `;` stay ragged (corpus
  273 groups). When every line of the group ends in the same column, the `;` lines up nothing and
  stays tight, like after a call statement (decided): `let plain = load( ""               ).expect( "load" );`
  / `let live  = load( "branch: live\n" ).expect( "load" );`.
- ✅ A chain with one call per line, when some of its calls are aligned, has the `(` of all its
  calls in one column, also of calls with other arguments or none: `.args         ( args )` /
  `.env_clear    ()` / `.process_group(0);` (decided). A chain with no aligned calls stays as it
  is (corpus: `.spawn_local(` / `.expect_throw(`). The `)` of its calls that end on their line go
  in one column too, but for a widest line that would move the others by more than 3 spaces: many
  lines moved for one is a high cost (decided): `.args         ( args              )` /
  `.env          ( "LANG", "C.UTF-8" )` / `.envs         ( env.iter().map( … ) )`.
- ✅ **Alignment cost** (decided): every space added to line things up is a cost, every line
  aligned a benefit. What aligns cheaply is aligned; the more spaces it takes, the less it is
  worth. Lines with the same structure, where only names and parameters differ, cost less: there
  is less risk that unrelated things look related. Cheap is at most 3 spaces (`CHEAP_MOVE`).
- ✅ Consecutive `let` statements binding tuples of as many names have their `,` and `)` aligned,
  when that makes the patterns at most 3 columns wider (decided): `let (failing, _  ) = …` /
  `let (notify , out) = …`. Not `(_         , mut stream_b)`.
- ✅ In aligned arguments, a leading `!` has a column of its own like `&`, so the calls line up:
  `assert!(  text.contains( … ), … )` / `assert!( !text.contains( … ), … )` (decided).
- ✅ Commas (`,`) are aligned in local columns: a comma gets at most 65 spaces before it, so a block
  may have several comma columns. A comma aligned with no other line has no space before it
  (decided, `peer.rs` `Peer::new`). When a block needs more, the line at the split goes with the
  side whose neighbour is closer in width: `self.identify()` with `&sid`, not with a long string.
- ✅ Closing delimiters that end a line (`) ]`, `) ,`) are terminators like commas: up to 65 spaces
  before them; elsewhere in a line at most 25 (decided). Not the `>` of a generic: padding inside
  `BoundsIn< Wf … >` is in the middle of a type, so it has the limit of 25 (decided).
- ✅ Consecutive crate attributes on one line have their closing `]` aligned, up to 65 spaces
  before it like other terminators (decided). The `)` that closes the attribute's own arguments
  goes with it: `) ]` is one terminator, and the `(` after the names lines up too, the arguments
  being one unit, whatever their number: no comma column inside them. A block comment in the arguments counts as one token,
  like a long identifier (decided). Not item attributes: `#[ test ]` above a long
  `#[ cfg_attr( … ) ]` stays as it is. An attribute on one line with a block comment inside keeps
  its tokens and comment, but its spacing is made like that of the others (one space between
  tokens), so a copy of the source never brings old padding along. A line comment in an attribute
  ends its line, and the attribute is formatted around it, like a long one:
  `#[ derive(\n   Debug, // why\n   Clone,\n) ]`. When that would lose the comment, as one between
  the arguments and `]`, the attribute is kept as written (decided).

  ```rust
  #![ doc = include_str!("../README.md")                      ]
  #![ doc   ( html_root_url = "https://docs.rs/thespis_impl" ) ]
  ```
- ✅ A crate attribute on several lines (`#![ warn( … ) ]`) has a blank line before and after it;
  other blank lines between crate attributes are removed (decided).
- ✅ In attributes, a nested list with a single simple item among other arguments stays tight,
  like a nested call: `cfg_attr( nightly, feature(doc_cfg) )`,
  `cfg(all( not(target_arch = "wasm32"), feature = "x" ))`. A wrapper's only list keeps its spaces:
  `cfg(not( target_arch = "wasm32" ))`.
- ✅ One-line crate attributes with a flat list (no nested `( … )`) are aligned like calls,
  whatever their names (not the attributes of an item, which differ in structure):

  ```rust
  #![ doc   ( html_root_url = "https://docs.rs/thespis_impl" ) ]
  #![ deny  ( missing_docs                                   ) ]
  #![ forbid( unsafe_code                                    ) ]
  #![ allow ( clippy::suspicious_else_formatting             ) ]
  ```

## 6. Comments

- ✅ A comment is separated from the item it describes by an empty `//` line (2 479 occurrences):

  ```rust
  /// Create a new address.
  //
  pub fn new( … )
  ```
- ✅ An empty `///` line at the end of a doc comment becomes the `//` separator.
- ✅ Same for attributes: consecutive attributes form one group, followed by an empty `//` line.
  No `//` between the attributes of a group:

  ```rust
  /// An executor that uses the current thread.
  //
  #[ derive( Debug, Clone ) ]
  #[ cfg_attr( nightly, doc(cfg( feature = "tokio_ct" )) ) ]
  //
  pub struct TokioCt
  ```
  ✅ Always, also for a single attribute without a doc comment (`#[ derive( Debug, Clone ) ]\n//\nenum Spawner`)
  and for an attribute on a statement.
- ✅ Exception (decided, no keeping): a single attribute stays on its item's line, without `//`,
  - always for `async_fn`, `async_fn_local`, `async_fn_nosend` (65 of 65 in the corpus):
    `#[ async_fn ] fn handle( &mut self, _msg: Ping ) -> String`;
  - for a one-line item next to another one-line item with the same attribute, so they align
    (items in a module get no blank line between them):

    ```rust
    #[ cfg( unix    ) ] mod unix;
    #[ cfg( windows ) ] mod windows;

    		#[ cfg( feature = "async_std"    ) ] InnerBh::AsyncStd   ( handle ) => Pin::new( handle ).poll( _cx ) ,
    		#[ cfg( feature = "async_global" ) ] InnerBh::AsyncGlobal( task   ) => Pin::new( task   ).poll( _cx ) ,
    ```
  Everything else goes on its own line: `#[ derive( Actor ) ]\n//\nstruct MyActor`.
- 👀 Regular comments before a statement also end with `//`:
  `// Try to reuse a free slot\n//\nif let …`
- 👀 Comments are never reflowed by the formatter.

## 7. Where clauses and signatures

- ✅ Always exactly 1 space after `where`, in both forms.
- ✅ One short bound that fits: `where` on the header line, 1 space before it:
  `impl<Event> Pharos<Event> where Event: 'static + Clone + Send`. Short: at most 50 characters,
  `Event:` included, and at most 5 components, a component being a name, a path or a lifetime
  (decided; `T: SpawnHandle<String> + SpawnHandle<u8> + Send + Sync` has 7 and 54 characters, so it
  goes in a block). Also for an empty body that stock writes on one line (`… where T: … {}`).
- ✅ An impl like the one next to it keeps its `where` on the header line, all bounds, when the line
  fits in 120 columns (decided): lines that are alike are worth more than a short line. Alike: the
  same shape of trait and of bounds, names left out (`SpawnBlocking<R> … where T: SpawnBlocking<R>,
  R: Send + 'static` for `&T`, `Box<T>`, `Arc<T>`; `TokioIo` / `YieldNow` for `Instrumented<T>`
  and `WithDispatch<T>`). The generics and the type it is for do not count.
- ✅ Consecutive one-line impls with a `where` clause align their `for`, `where` and `{}` (decided):
  they stay on one line because they are alike, so they line up. An impl joins the group of the
  one before it when it implements the same trait or is for the same type (§4, decided): `TokioIo`
  impls / blank / `YieldNow` impls, and each group aligns on its own.
- ✅ A single bound in a block has no comma: `where T: Send + Sync` (decided; corpus 59 of 59).
- ✅ Otherwise a block: blank line after the header, then the bounds one per line, `,` aligned:

  ```rust
  impl<A, M> Address<M> for Addr<A>

  	where A: Handler<M> + 'static ,
  	      M: Message              ,
  {
  ```
  ✅ One blank line between the `where` block and `{`.
- ✅ The `:` of the bounds is aligned only when the left-hand sides are of similar length. When they
  differ too much (`M` vs `<T as Sink<M>>::Error`), aligning hurts readability: leave the outlier
  unaligned, and align the others (decided): the bounds whose name is less than 20 wider than the
  shortest. Same idea as rustfmt's `struct_field_align_threshold`. Borderline cases may go either way;
  the formatter just needs a threshold.
  ✅ Threshold: don't align when two names differ in length by 20 or more characters.
  ❓ Does the same threshold apply to all alignment (§5)?
- ✅ A signature over 120 columns is broken before `->`: the return type goes on the next line,
  indented, starting with `->`.

  ```rust
  pub async fn observe_shared( &self, options: ObserveConfig<Event> )

  	-> Result< Events<Event>, <Self as Observable<Event>>::Error >
  ```
  ✅ With a blank line before the `->` line, as above.
- ✅ Only if the parameter list itself still exceeds 120: one parameter per line, `(` and `)` on
  their own lines, `:` and `,` aligned, trailing comma, then `-> Type` with no blank line (decided,
  `err_ctx`: the `)` alone already separates it). A leading `&` or `*` has its own column, its
  lifetime or `mut` a second one, and the types line up in a third (decided):
  `a: &    str ,` / `b: &mut Vec<u8> ,` / `c:      usize ,` / `d: &'a  [u8] ,`, and
  `count:          u64 ,` / `name : &'static str ,`.

  ```rust
  	pub fn err_ctx
  	(
  		addr   : &WeakAddr<Self>                 ,
  		sid    :  impl Into<Option< ServiceID >> ,
  		context:  impl Into<Option< String    >> ,
  	)
  		-> PeerErrCtx
  ```

## 8. Line width

- ✅ Target width 120 columns: the formatter breaks lines that exceed it.
- ✅ A chain stays on one line as long as the line fits (`chain_width = 120`; decided, corpus 971
  one-line chains vs 12 split). Except a chain of more than 5 components (§1) with at least 3 calls,
  the root's included, longer than 70 characters on one line: it is split (decided):
  `tracing_subscriber::fmt::Subscriber::builder()` / blank / `.with_max_level( … )` / `.init();`,
  `f.debug_struct( … ).field( … ).field( … ).finish()`. Not `self.map.read().values().any( … )`
  (short), `exec.spawn_handle( … ).expect( "…" )` (2 calls), nor the condition of an `if`, `while`
  or `for`, nor a line that can align with its neighbours (§1). Except a chain nested two calls deep, which splits from 57
  characters, like a call's arguments (§2), so the line does not end in `) ) ),`:

  ```rust
  _ =>
  {
     Box::new( future::ok
     (
        Response::builder()
           .status( StatusCode::NOT_FOUND )
           .body  ( Body::empty()         )
           .unwrap()
     ))
  }
  ```
- ✅ Hard limit 150 columns, never exceeded. Lines may go past 120 when breaking them would destroy
  alignment with neighbouring lines (aligned lines only work unbroken). Anything that can be split
  cleanly, like a signature at `->`, is split at 120.
- ✅ A `let` too long for one line breaks after `=`, with a blank line before the value
  (decided; `rhs_next_line_blank`). Like any statement with a blank line in it (§4), it gets
  2 blank lines before and after. A call on
  the value line that is still too long or complex splits by the call rules (§2):

  ```rust
  	let ( mut peer, peer_mb, peer_addr ) =

  		CborWF::create_peer( name, socket, 1024, 1024, exec.clone(), None, delay ).expect( "spawn peer" );
  ```
- ✅ Comments and string literals are never broken, so they may pass 120 (§6).

---

## Feasibility in rustfmt (to be filled in)

| Rule | rustfmt option / work needed |
|---|---|
| Tabs | `hard_tabs = true` |
| Braces on own line | `brace_style = "AlwaysNextLine"`, `control_brace_style = "AlwaysNextLine"` |
| `else` after blank line | patch |
| Spaces inside parens / generics | patch (removed option `spaces_within_parens_and_brackets`) |
| Blank lines kept | `blank_lines_upper_bound = 3` |
| Blank lines *added* around blocks | patch |
| Struct field alignment | `struct_field_align_threshold` (aligns `:` only, not `,`) |
| Other alignment | patch or post-pass: the hard part |
| `//` after comments and attributes | patch (rustfmt keeps them if present; adding them is new) |
| `where` on header line | patch |

## 9. `use` statements

- ✅ **Form A**, one line, tight `::`, when it fits in the line width:

  ```rust
  use crate::{ import::*, ActorBuilder, ActorInfo, WeakAddr };
  ```
- ✅ **Form C**, a block in aligned columns, when it doesn't fit on one line. The `::` before
  the list is spaced *because* it is aligned as a column separator. Paths stay tight
  (`futures::executor`). `}` and `,` are aligned too:

  ```rust
  use
  {
  	thespis           :: { *                                       } ,
  	futures::executor :: { block_on                                } ,
  	std               :: { error::Error, num::NonZeroUsize, thread } ,
  };
  ```
- ✅ In form C, a long list is split by **repeating the root** on several lines rather than
  making one line very long (`pharos/src/lib.rs`):

  ```rust
  	std     :: { fmt, error::Error as ErrorTrait, ops::Deref, any::type_name  } ,
  	std     :: { task::{ Poll, Context }, pin::Pin, future::Future, sync::Arc } ,
  ```
  ✅ Split evenly (decided, replaces greedy): as few rows as fit in the line width, with the items
  spread so the widest row is as narrow as possible. Splitting must not make the block wider than
  needed.
- ✅ Nested block (decided, no keeping): a root that would need **3 rows or more** as flat rows
  becomes `prefix::`, then `{` on the next line, with rows inside following the same rules and `as`
  aligned; 2 rows stay flat, except when the root has several segments (`futures::channel::mpsc`,
  repeating it is noisy) or the list has direct renames (`Sender as FutSender`, they read better
  in a column): then 2 rows are nested too. Adjacent entries with the same root go in one block. Not for the
  single root of `use root::{ … }`. Example (`pharos/src/lib.rs`):

  ```rust
  	futures::channel::mpsc::
  	{
  		self                                      ,
  		Sender            as FutSender            ,
  		UnboundedSender   as FutUnboundedSender   ,
  	},
  ```
- ✅ Plain paths are rows too, split at the last `::`: `wire_format :: * ,`.
- ✅ Blank lines between entries are kept; each part between them is aligned on its own (the corpus
  never aligns across them). A path 25 or more characters longer than the shortest in its group is
  not aligned (same threshold as §5; `where` bounds in §7 keep 20, decided on an example).
- ✅ `//` comments on their own lines between the entries of `use { … }`, or before the first one,
  stay above the entry that follows them and end an alignment group, like a blank line (decided,
  `thespis_impl/src/lib.rs`, chat client `entrypoint.rs`). A `use` with any other comment inside
  (after an entry on its line, inside `root::{ … }`, or `/* */`) is left as it is formatted by
  stock rustfmt (none in the corpus).
- ✅ Imports sorted (decided): `self` and `import::*` first, then snake_case names, CamelCase names
  and UPPER_CASE names, each in byte order: `lock::Mutex, ready, SendError, Sender, Sink`. Roots,
  lists and nested lists are sorted; each part between blank lines is sorted on its own.
- ✅ Within a part, the flat rows come first, then the nested blocks, each after a blank line.
- ✅ Braces around a single item are removed: `convert::TryFrom`, `thespis :: * ,` (not `io::{ self }`,
  and not for an entry whose root another entry shares, as those are merged). But in a group of
  aligned rows where another row has a list of several items, a single item keeps its braces, so
  the lists line up (decided): `crate::iface :: { *  } ,` / `futures_task :: { FutureObj, … } ,`.
  Only when all the aligned rows have one item do the braces go.
- `use crate :: { … }` on one line (62 times in the corpus) is an inconsistency, to become form A.
- ✅ **Runs of one-line items.** Two or more consecutive one-line `mod x;` or `use path::rest;` items
  with the same indentation are laid out together (decided, `thespis_remote` `peer.rs`). Their
  keywords line up, a shorter or missing visibility padded before them, whatever its width. The `;`
  of `mod` items lines up; `use` items are rows like those of a `use` block, `path :: rest ;`.
  Braces around a single item are removed, `crate::{ import::* }` → `crate::import :: *`
  (decided). The `}` of a list lines up with those of the other lists only, then the `;` of all
  (decided: `{ * }` is not padded to the width of a name).
  ```rust
      mod peer_event       ;
  pub mod request_error    ;

  pub use peer_err         :: { PeerErr, PeerErrCtx } ;
      use request_error    :: RequestError            ;
  pub use response         :: Response                ;
  ```
- Convention (not formatting, see `/data/doc/code/CLAUDE.md`): external imports are grouped once in an
  `import` module in `lib.rs` / `main.rs`, and other modules use `crate::import::*`.

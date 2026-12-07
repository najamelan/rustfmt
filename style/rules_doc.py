#!/usr/bin/env python3
"""Generate StructuralFormatting.md: every rule of structural formatting with an example as stock
rustfmt formats it and as the fork formats it with tests/config/structural_formatting.toml.

Both outputs are produced by running the formatters on the same input, so the document never shows
an example that the formatter does not produce. Run from anywhere after `cargo build --release`:

    python3 style/rules_doc.py

Stock rustfmt is the `rustfmt` of the toolchain this repository pins, with an empty config.
"""

import os, subprocess, sys, tempfile, textwrap

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONFIG = os.path.join(ROOT, "tests/config/structural_formatting.toml")
FORK = os.path.join(ROOT, "style/rustfmt-fork")
OUT = os.path.join(ROOT, "StructuralFormatting.md")


def run(cmd, src):
    r = subprocess.run(cmd, input=src, capture_output=True, text=True, cwd=ROOT)
    if r.returncode != 0 or not r.stdout:
        sys.exit(f"{cmd[0]} failed on:\n{src}\n{r.stderr}")
    return r.stdout


def stock(src, empty):
    return run(["rustfmt", "--edition", "2021", "--config-path", empty, "--emit", "stdout"], src)


def fork(src):
    return run([FORK, "--edition", "2021", "--config-path", CONFIG, "--emit", "stdout"], src)


def block(code):
    code = code.rstrip("\n")
    return f"```rust\n{code}\n```\n"


# (section, [(title, text, source)]). The text says the rule; the source is formatted by both.
RULES = [
    ("Indentation", [
        ("Smart tabs: tabs indent, spaces align",
         "Tabs for indentation, spaces for alignment (`hard_tabs`). Lines are only aligned with "
         "lines indented with the same tabs, so everything lines up whatever tab width a reader "
         "chooses. The tab width (`tab_spaces`) only counts for the line width limits.",
         """
impl Pharos {
    fn new(capacity: usize) -> Self {
        let observers = Vec::with_capacity(capacity);
        let free_slots = Vec::new();
        if evt.code() != "Enter" || evt.shift_key() || retries.count() > MAX_RETRIES {
            return Self { observers, free_slots, closed: false };
        }
        Self { observers, free_slots, closed: true }
    }
}
"""),
    ]),
    ("Braces and blocks", [
        ("Opening brace on its own line",
         "For items, functions, impls, blocks, control flow and multi-line struct literals.",
         """
impl<A> fmt::Debug for Addr<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Addr")
    }
}
"""),
        ("`else` on its own line, after a blank line",
         "The `else` branch is set apart from the `if` branch like two blocks.",
         """
fn f(observer: &Observer) {
    if !observer.is_closed() {
        count += 1;
        notify(observer);
    } else {
        remove(observer);
        log_removed(observer);
    }
}
"""),
        ("One-line blocks",
         "A block other than a function or loop body with a single simple statement goes on one "
         "line: at most 3 parts, each path, literal, call, method call, field access, operator, "
         "`?`, `.await`, macro call, `return`, `break` or `continue` counting 1 "
         "(`one_line_simple_blocks`). An `if`/`else` chain whose branches each hold one value "
         "goes on one line per branch, braces and shared parts aligned, when every line has at "
         "most 5 components or the branches make the same calls with as many arguments; "
         "otherwise each branch is judged on its own. "
         "An `if` needs a condition of at most 50 characters, and no block goes on one line in a "
         "statement of more than 5 components (each path segment, method, field, `.await`, macro "
         "name and literal counts 1): `exec.spawn( async { println!( \"…\" ); } )` opens.",
         """
fn f() {
    if repo.find_commit(oid)?.message().is_ok_and(|m| m.starts_with(sync::MESSAGE)) {
        found.push(oid);
    }
    if seen_size == 0 {
        count += 1;
    }
    if done {
        break;
    }
    if closed {
        return Err(ErrorKind::Closed.into());
    }
}

fn lib_function(exec: impl Spawn) {
    exec.spawn(async { println!("I can spawn from a library"); }).expect("spawn task");
}
"""),
        ("Match arms: blocks only for several lines",
         "An arm whose body is one expression has no block and no comma after a block "
         "(`match_arm_multi_line_block`, `match_block_trailing_comma = false`). An empty arm stays "
         "`{}`. A body that takes several lines goes in a block.",
         """
fn f() {
    match evt {
        Event::Closed => {
            self.closed = true
        }
        Event::Quiet => {}
        Event::Data(data) => self.handle_data_with_a_long_name(data, &mut self.buffer, &self.config, retries, timeout),
    }
}
"""),
        ("A `match` as the whole arm body stays on the arm line",
         "It saves a block and a level of indentation. The same for an `if` without `else`.",
         """
fn f() {
    match evt {
        Poll::Ready(p) => match p {
            Ok(_) => Poll::Ready(Ok(())),
            Err(e) => Poll::Ready(Err(e)),
        },
        Poll::Pending => Poll::Pending,
    }
}
"""),
        ("Split calls: `(` on its own line, one argument per line",
         "A call broken over several lines puts `(` on its own line under the start of the "
         "statement, one argument per line, commas aligned, and a trailing comma unless there is "
         "one argument (`call_args_vertical`). A call or macro call with at least 4 arguments that "
         "take at least 57 characters together is split even when it fits, unless it is itself an "
         "argument of a call.",
         """
fn f() {
    write!(f, "Mailbox<{}> ~ id: {}, name: {}", std::any::type_name::<A>(), &self.info.id, self.info.name);
    t.set_inner_text(&format!("{} ({}, {}) {}", self.inner.type_name(), self.id(), self.name(), x));
}
"""),
        ("Attribute lists that don't fit use the same form",
         "They close tight, `)]`, and are split for width only (`attr_fn_like_width = 120`).",
         """
#![warn(anonymous_parameters, missing_copy_implementations, missing_debug_implementations, nonstandard_style, rust_2018_idioms, trivial_casts)]
"""),
        ("Struct definitions: one field per line",
         "Always, whatever the source (`one_line_struct_def = false`).",
         """
struct Sum { total: u64, inner: Addr<SumIn> }
"""),
        ("Like structs go on one line, aligned",
         "A struct next to one with the same attributes goes on one line with its attribute when "
         "it fits, so they align (`one_line_like_structs`). A tuple struct among them has its name "
         "padded too.",
         """
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct NewChatMsg(pub String);
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct SetNick {
    pub nick: String,
}
"""),
        ("Like functions go on one line, aligned",
         "A short function (one statement of at most 10 components) next to a function with the "
         "same signature apart from its name goes on one line, aligned (`one_line_like_fns`). "
         "Alone it is split as usual.",
         """
async fn bob(conn: Endpoint) {
    subscriber(conn, "Bob").await;
}
async fn alice(conn: Endpoint) {
    subscriber(conn, "Alice").await;
}
"""),
        ("Impls of one associated type, aligned",
         "A trait impl whose only item is a plain `type X = …;` goes on one line next to an impl "
         "of the same trait and type, aligned (`one_line_type_impls`).",
         """
impl Message for Join {
    type Return = Result<Welcome, ChatErr>;
}
impl Message for SetNick {
    type Return = Result<(), ChatErr>;
}
impl Message for NewChatMsg {
    type Return = ();
}
"""),
        ("An async body opens on the signature line",
         "A function whose body is only an async block, plain or pinned, opens it on the "
         "signature line and closes both on one line: the pinning is boilerplate, the block holds "
         "what the function does, and it loses a level of indentation (`fn_async_body_same_line`).",
         """
impl Handler<Add> for Sum {
    fn handle(&mut self, msg: Add) -> Return<'_, ()> {
        Box::pin(async move {
            self.count += msg.0;
            self.total += msg.0;
        })
    }
}
"""),
        ("A chain on a closing brace starts on that line",
         "When the root of a chain ends with a closing brace, the chain starts on its line, as "
         "many calls as fit: `}.boxed()`, `}).await`. A blank line before the `}` makes the call "
         "stand out (`chain_after_closing_brace`).",
         """
fn f() {
    let fut = async move {
        let x = rx.next().await;
        process(x);
    }
    .boxed();
    spawn(async move {
        let x = rx.next().await;
        process(x);
    })
    .await;
}
"""),
        ("A short root keeps a call on a block on its line",
         "A plain root (`exec`, `self.exec`) keeps a first call whose last argument is a block "
         "(an async block, or a closure formatted with a block) on its line, and the chain goes "
         "on after the closing brace. A vertical chain would indent the whole block once more and "
         "gain nothing.",
         """
fn lib_function(exec: impl Spawn, tx: Sender<&'static str>) {
    exec.spawn(async {
        tx.send("I can spawn from a library").expect("send string");
    })
    .expect("spawn task");
}
"""),
        ("Empty bodies stay `{}`",
         "On the line of the header, for functions, traits, structs, enums, modules, loops and "
         "`if`/`else`. A trait header continued on deeper lines gets it on its last line, after a "
         "blank line that separates the header from its bounds.",
         """
pub trait PeerExec: SpawnHandle<Response> + LocalSpawnHandle<Response> + SpawnHandle<()> + Send + Sync + Unpin + 'static {}

struct Marker {}

fn noop() {}
"""),
    ]),
    ("Spacing inside delimiters", [
        ("Spaces inside parentheses",
         "Calls, signatures, tuple structs, patterns: `fn new( capacity: usize )`, `Ok( x )` "
         "(`spaces_within_delimiters`). A single argument of at most 3 characters stays tight: "
         "`Err(e)`, `Ok(())`. Visibility stays tight: `pub(crate)`.",
         """
pub(crate) fn new(capacity: usize) -> Result<Self, Error> {
    let v = Vec::with_capacity(capacity);
    if let Some(observer) = opt {
        return Err(e);
    }
    Ok(Self { v })
}
"""),
        ("Nested parentheses are tight",
         "A nested call is tight, whatever its arguments, so it is clear which group each "
         "parenthesis belongs to. Only the outermost call is spaced.",
         """
fn f() {
    addr.call(Add(10));
    let res = exec.block_on(increment_spawn_handle(4, exec.clone()));
    assert!(matches!(res, Err(ThesErr::MailboxClosed { .. })));
    div.set_inner_html(&format!("The pong value is: {}", res));
}
"""),
        ("Short wrappers",
         "A call whose only argument is a call, both names and their `(` in at most 11 characters, "
         "is a wrapper: tight, with the spaces on the call inside, which holds the content. "
         "Methods are not wrappers, nor a macro around a call or the other way round.",
         """
fn f() {
    let a = Ok(Some("not tight"));
    let b = Some(Err(WireErr::from(e)));
    let c = Some(Box::new(rx));
    x.push(format!("{name} {version}"));
    assert!(m("uploads", "uploads"));
}
"""),
        ("Tuples are tight",
         "Tuples of several items are tight in every position, unless an item has delimiters of "
         "its own.",
         """
fn f() -> (A, B) {
    let (a, b) = pair;
    for (i, opt) in list.iter().enumerate() {}
    let c = (Box::new(trans_a), 64);
}
"""),
        ("Generics: spaces set off the type from its wrappers",
         "The `< >` that directly contains a generic type whose own arguments are one word gets "
         "spaces, the brackets outside it stay tight. Inside a spaced list, generic lists are "
         "tight. Trait objects with generic traits or several bounds count as generic types.",
         """
struct S {
    a: Rc<LocalSet>,
    b: Vec<Option<Sender<Event>>>,
    c: HashMap<String, Vec<u8>>,
    d: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    e: Box<dyn Future<Output = ()> + Send>,
    f: Box<dyn Fn()>,
}
"""),
        ("Attributes with spaces",
         "`#[ derive( Debug, Clone ) ]`. The 3-character rule applies: `#[ test ]` but `#[foo]`. "
         "A wrapper whose only argument is a list stays tight: `doc(cfg( feature = \"x\" ))`.",
         """
#[derive(Debug, Clone)]
#[cfg_attr(nightly, doc(cfg(feature = "tokio_ct")))]
pub struct TokioCt;

#[test]
fn t() {}
"""),
        ("Struct literals: one line or one field per line",
         "A space before the brace everywhere. Split with 2 fields or more and 6 components or more "
         "(a field counts 1 for its name plus the parts of its value), else one line if it fits. "
         "When split, the brace goes on its own line and the commas align "
         "(`struct_lit_brace_next_line`).",
         """
fn f() {
    let a = ChatMsg { time: time as f64, sid, txt };
    let b = ChatMsgIn { sid: self.id, txt: msg.0 };
}
"""),
        ("Arrays on several lines: `[` on its own line",
         "An array that is a value, after `=`, `=>` or `return`, or the arguments of a macro like "
         "`vec!`, has its `[` on a line of its own, like the brace of a struct literal "
         "(`struct_lit_brace_next_line`). Not an argument of a call.",
         """
fn f() {
    let env = [("GITOFISH_REPO", target.name.clone()), ("GITOFISH_OLD", old_text), ("GITOFISH_NEW", new.to_string())];
}
"""),
        ("Arrays: a blank line around items on several lines",
         "An item of an array on several lines has a blank line before and after it, so the "
         "items stand apart, like match arms on several lines. A `&` before the `[` goes with it "
         "on its own line.",
         """
pub const BUILT_IN: &[BuiltIn] = &[
    BuiltIn { name: "systemd", when: &["systemd/**", "fstab", "crypttab"], check: None, run: Some(&["systemctl", "daemon-reload"]), unit: None },
    BuiltIn { name: "sysctl", when: &["sysctl.conf", "sysctl.d/**"], check: None, run: Some(&["sysctl", "--system"]), unit: None },
];
"""),
        ("Struct fields with attributes: a blank line around each",
         "When fields have attributes, each field on several lines, with its attributes, has a "
         "blank line before and after it.",
         """
struct Declared {
    #[serde(default)]
    when: Option<Vec<String>>,
    #[serde(default)]
    check: Option<CommandLine>,
}
"""),
        ("Similar one-line literals align",
         "Also across different names. The `;` after them gets a space only when it lines up with "
         "a shorter line.",
         """
fn f() {
    let sum = Sum { total: 5, inner: sum_in_addr };
    let sum_in = SumIn { count: 0 };
}
"""),
    ]),
    ("Blank lines", [
        ("Between items: 2, or 3 next to a long body",
         "3 blank lines between an item whose body has 12 lines or more and another item with a "
         "body, else 2. The same between methods. A one-line item gets 2 (`structural_blank_lines`).",
         """
const MAX: usize = 5;
fn short() {
    a();
}
fn long() {
    a();
    b();
    c();
    d();
    e();
    f();
    g();
    h();
    i();
    j();
    k();
    l();
}
fn other() {
    a();
}
"""),
        ("Imports",
         "1 blank line between the `mod x;` lines and the `use` statements; 2 after the imports, "
         "or 3 before an impl, trait, function or module with a long body.",
         """
mod common;
use std::fmt;
fn f() {
    a();
}
"""),
        ("Around block statements: 2",
         "Before and after a block statement (`if`, `match`, loops…) and any statement with a blank "
         "line in it. A comment above a block belongs to it.",
         """
fn f() {
    let a = 1;
    let b = 2;
    // Check the size.
    if a > b {
        grow(a);
        log(b);
    }
    done(a);
}
"""),
        ("Between statements: logical groups",
         "`let`s in a row stay together, with `mut` in a column of its own when they align, and "
         "a group of them is set apart from the code that uses it. A log line on its own "
         "(`debug!`, `info!`, …) sticks to the statement after it; 2 or more in a row stay together "
         "and are set apart. Statements of the same kind stay together when they make the same call "
         "or are alike (a fifth of their names in common, or 80% the same form); statements of "
         "different kinds are set apart. No blank line before `return`, `break` or `continue`, nor "
         "before the value that ends a block after an assignment. Decided on the author's code: the "
         "rules agree with about three quarters of the blank lines written between statements.",
         """
fn f(&mut self) -> usize {
    let a = 1;
    let mut b = a.clone();
    info!("call with Show");
    let resp = addr.call(Show).await.expect("Call failed");
    assert_eq!(resp, 5);
    assert_eq!(resp2, 5);
    debug!("a");
    debug!("b");
    n.set_inner_text(&nick);
    m.set_inner_text(line);
    self.count += 1;
    if b > 3 { return 0; }
    self.count
}
"""),
        ("A comment on its own line has a blank line before it",
         "When code comes before it, also a `///` comment and between match arms, fields and `use` "
         "entries; not after an opening bracket, `=`, `=>`, an attribute or another comment.",
         """
fn f() {
    let a = 1;
    // Check the size.
    grow(a);
    match a {
        1 => one(),
        // The rest.
        _ => other(),
    }
}
"""),
        ("The start of a file",
         "The file's leading comment sticks to the code; 1 blank line after the crate's inner "
         "attributes.",
         """
// The crate.
#![forbid(unsafe_code)]
mod actor;
"""),
        ("A last block statement gets 1",
         "Nothing follows it to set it apart from, so 2 would make it stand out on one side only. "
         "Unless what comes before it needs 2.",
         """
fn f() {
    let msg = msg.clone();
    async move {
        debug!("PubSub: Send to subscriber");
        send(msg).await;
    }
}
"""),
        ("Start and end of a body",
         "No blank line after `{` nor before `}`; 1 after the inner attributes that start a body. "
         "Exactly 1 before a closing delimiter "
         "with a call on it (`}).await`, `}.boxed()`), so the call stands out.",
         """
fn f() {

    #![allow(clippy::await_holding_lock)]
    let x = 1;
    spawn(async move {
        let y = x + 1;
        process(y);
    })
    .await;

}
"""),
        ("Statements with a delimiter on its own line: 1",
         "Before and after a statement like `let err = X` / `{` / fields / `};`.",
         """
fn f() {
    let a = 1;
    let err = PeerErr::HandlerDead { ctx: ctx.context("handler dead"), sid: self.sid.clone(), extra: more };
    let b = 2;
}
"""),
        ("Match arms on several lines: 1 around them",
         "An arm with a block body or a vertical or-pattern. One-line arms stay together.",
         """
fn f() {
    match x {
        A => 1,
        B => {
            let y = 2;
            y + 1
        }
        C => 3,
        D | E => 4,
        F => 5,
    }
}
"""),
    ]),
    ("Alignment", [
        ("Struct fields",
         "The `:` aligns with no space before it on the longest name, and the trailing `,` aligns "
         "(`anchor_alignment`).",
         """
struct Pharos {
    observers: Vec<Option<Sender<Event>>>,
    free_slots: Vec<usize>,
    closed: bool,
}
"""),
        ("Enum variants",
         "Declarations always align their columns and their trailing `,`, unit variants too.",
         """
enum Spawner {
    Runtime(Rc<Runtime>),
    Handle(Handle),
}
"""),
        ("Anchors: the first `=`, `:` or `=>`",
         "Consecutive lines with the same anchor align on it, whatever the rest. Not when the parts "
         "before the anchor differ in width by 25 or more; the outlier then stands alone. A blank "
         "line ends a group.",
         """
fn f() {
    let c = inner.get_config();
    let buffer_size = c.size;
    self.count = 0;

    let x = 1;
}
"""),
        ("Match arms: short patterns align too",
         "Aligned `=>` are worth much: a short pattern is padded to the longest arm, however short "
         "it is, within the limit of 24 spaces.",
         """
fn f() {
    match before.get(name) {
        None => installed.push(format!("{name} {version}")),
        Some(old) if old != version => upgraded.push(format!("{name} {old} → {version}")),
        Some(_) => {}
    }
    match self.cid() {
        x if x.is_null() => WireType::IncomingSend,
        _ => WireType::IncomingCall,
    }
}
"""),
        ("Match arms: `=>` and commas",
         "Consecutive one-line arms align their commas, ` ,`. The last arm has a comma only when it "
         "is aligned with others (`match_arm_commas_aligned`). A trailing comment is not part of "
         "the arm: the commas are aligned without it, and it stays after the comma.",
         """
fn f() {
    match self.kind {
        Kind::Start => self.begin(),
        Kind::BlockOne => self.block(1), // one
        Kind::Other(x) => x,
    }
}
"""),
        ("Arm bodies with the same call align in columns",
         "They stay on one line each when the aligned lines fit in 150: alignment wins over "
         "splitting and over `max_width`.",
         """
fn f() {
    match self.name() {
        true => write!(f, "Mailbox<{}> ~ id: {}", std::any::type_name::<A>(), &self.info.id),
        false => write!(f, "Mailbox<{}> ~ id: {}, name: {}", std::any::type_name::<A>(), &self.info.id, self.info.name),
    }
}
"""),
        ("Patterns align in columns",
         "Variant names may differ. Tight groups stay tight unless one of them is spaced; with the "
         "same contents their `(` lines up. Variant calls that are the whole body align too.",
         """
fn f() {
    match a.send(msg).await {
        Ok(_) => Ok(Response::Nothing),
        Err(_) => Err(PeerErr::HandlerDead { ctx }),
    }
    match result {
        Ok(handle) => Ok(handle.await),
        Err(err) => Err(err),
    }
}
"""),
        ("Or-patterns: one alternative per line",
         "Padded to the same width, the `|` under the `>` of `=>`; a leading `&` is right-aligned "
         "so the paths line up (`or_patterns_vertical`).",
         """
fn f() {
    match (req.method(), req.uri().path()) {
        (&Method::GET, "/") | (Method::GET, "/index.html") | (&Method::GET, "/big_file.html") => index(),

        _ => not_found(),
    }
}
"""),
        ("A lone line after one blank line joins the group",
         "When it has the same structure and fits in the group's columns: the group's own lines "
         "never move.",
         """
fn f() {
    match req {
        (&Method::GET, "/") => simple_file_send(INDEX),
        (&Method::GET, "/big_file.html") => simple_file_send(BIG),

        (&Method::GET, "/no_file.html") => {
            not_found();
            log();
        }
    }
}
"""),
        ("Calls in columns",
         "Further columns (`,` and closing delimiters) align when the lines are similar (55% of "
         "their tokens match) and call the same function. The delimiters that line up take the "
         "same form on every line: if one needs spaces, all get them. A call nested last, `) )`, "
         "is tight so the nesting shows.",
         """
fn f() {
    col.insert("Address<Ping>", Box::new(addr1.clone_box()));
    col.insert("Actor1", Box::new(addr1));
    col.insert("Actor2", Box::new(addr2));
}
"""),
        ("Calls: same method, same call",
         "Calls of the same method on different receivers line up their `.`, also for a field or "
         "`.await` as the last argument. Lines that each are "
         "a call of the same function, with as many arguments, align their end of line even far "
         "away: the same structure on every line pays for the spaces.",
         """
fn f() {
    match before.get(name) {
        None => installed.push(format!("{name} {version}")),
        Some(old) if old != version => upgraded.push(format!("{name} {old} → {version}")),
        Some(_) => {}
    }
    n.set_inner_text(&format!("{}: ", nick));
    m.set_inner_text(line);
    t.set_inner_text(&format!("{:02}:{:02}:{:02} - ", time.get_hours(), time.get_minutes(), time.get_seconds()));
}
"""),
        ("Commas and terminators: local columns",
         "A comma or a closing delimiter that ends a line gets at most 65 spaces before it, so a "
         "block may have several columns; elsewhere in a line, at most 25. A comma aligned with no "
         "other line has no space before it.",
         """
fn f() {
    let p = Peer {
        outgoing: Some(Box::new(sink)),
        addr: addr.clone(),
        responses: HashMap::new(),
        a_long_field_name_that_is_set_from_elsewhere: "a long string value that takes a lot of room",
    };
}
"""),
        ("Common last calls get their own column",
         "In a list of `name: value ,` lines, values that end with the same method calls have "
         "them in a column, at most 25 spaces from the shortest receiver: all the calls they have "
         "in common, with their `?`, not only the last one. Not in statements.",
         """
fn err_ctx(addr: &WeakAddr<Self>) -> PeerErrCtx {
    PeerErrCtx {
        peer_id: addr.id().into(),
        peer_name: addr.name().into(),
        context: None,
    }
}

fn parse(pid: &str, start: &str) -> Option<Self> {
    Some(Self { pid: pid.parse().ok()?, start: start.parse().ok()? })
}
"""),
        ("Method chains",
         "A chain stays on one line while it fits (`chain_width = 120`), unless it has more than 5 "
         "components and at least 3 calls, the root's included, and is longer than 70 characters "
         "(not in a condition, nor a line that aligns with its neighbours: `let`s in a row, "
         "statements that make the same call, struct literal fields). Split, it has a blank line "
         "between its root and its first call (`chain_blank_after_root`), and the `(` of "
         "consecutive calls align; an empty `()` ends a group. When some calls are aligned, the "
         "`(` of all the calls go in one column, and their `)` too, but for a long outlier.",
         """
fn f() -> Response<Body> {
    Response::builder().status(StatusCode::NOT_FOUND).header("content-type", "text/plain").body(Body::empty()).unwrap()
}

fn main() {
    tracing_subscriber::fmt::Subscriber::builder().with_max_level(tracing::Level::INFO).init();
}

fn spawn(command: &mut Command) {
    command
        .args(args)
        .current_dir(dir)
        .env_clear()
        .env("PATH", PATH)
        .env("LANG", "C.UTF-8")
        .stdin(input)
        .stdout(out.try_clone()?)
        .process_group(0);
}
"""),
        ("A group of `let` statements",
         "When some of their `;` are aligned, all are, and tuples of as many names align their `,` "
         "and `)` when that costs at most 3 columns; a blank line follows a group of 2 or more "
         "`let` before another statement. A leading `!` in arguments has a column of its own.",
         """
fn f() {
    let f = Fixture::new();
    let (failing, _) = notifier(&f, true);
    let (notify, out) = notifier(&f, false);
    first_push(&f, &[("index.html", "v1")]);
    assert!(text.contains("  M index.html"), "{text}");
    assert!(!text.contains(&c2.to_string()), "{text}");
}
"""),
        ("`&&` and `||` chains: one operand per line",
         "From 60 characters on one line. The operators stand left of the chain's column so the "
         "operands line up, comparisons align on their operator, and the body starts on a new line "
         "(`bool_chain_split`). A leading `!` has a column of its own. In parentheses, the `(` and "
         "`)` go on lines of their own.",
         """
fn f() {
    if evt.code() != "Enter" || evt.shift_key() || retries.count() > MAX_RETRIES {
        return;
    }
}

fn digits(value: &str) -> Option<String> {
    (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())).then(|| value.to_string())
}
"""),
        ("Binary operators line up",
         "An operator with spaces around it starts a column of its own, so the rest of the line "
         "lines up. An arm body that ends with a block still has its comma aligned.",
         """
fn mode(exec: bool, mode: Option<u32>) -> u32 {
    match (self.ids.is_some(), mode) {
        (_, Some(m)) => m & 0o775,
        (false, None) => DEFAULT_FILE | if exec { 0o110 } else { 0 },
        (true, None) => ROOT_FILE | if exec { 0o100 } else { 0 },
    }
}
"""),
        ("Generics align only when alike",
         "As many arguments, also for the generics at the same place in them. When tight and "
         "spaced generics align, all become spaced, but a wrapper's brackets stay tight.",
         """
impl Peer {
    pub fn new(outgoing: impl BoundsOut<Wf>, exec: impl SpawnHandle<Result<Response<Wf>, PeerErr>> + Send + Sync + 'static, bp: Option<Arc<Semaphore>>, grace_period: Option<Duration>) -> Result<Self, PeerErr> {
        todo!()
    }
}
"""),
        ("Crate attributes align",
         "Consecutive one-line crate attributes align their `(` and closing `) ]`; the arguments "
         "are one unit. A crate attribute on several lines has a blank line before and after it.",
         """
#![doc = include_str!("../README.md")]
#![doc(html_root_url = "https://docs.rs/thespis_impl")]
#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![allow(clippy::suspicious_else_formatting)]
"""),
    ]),
    ("Comments and attributes", [
        ("An empty `//` line ends doc comments and attributes",
         "It separates them from the item, and an empty `///` at the end becomes it. Always, also "
         "for a single attribute and on statements (`attribute_separator_lines`).",
         """
/// An executor that uses the current thread.
#[derive(Debug, Clone)]
#[cfg_attr(nightly, doc(cfg(feature = "tokio_ct")))]
pub struct TokioCt {
    exec: Rc<Runtime>,
}
"""),
        ("A single attribute on its item's line",
         "Always for `async_fn`, and for a one-line item next to one with the same attribute, so "
         "they align (`one_line_attributes`).",
         """
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

impl Handler<Ping> for MyActor {
    #[async_fn]
    fn handle(&mut self, _msg: Ping) -> String {
        "pong".into()
    }
}
"""),
        ("A line comment in an attribute ends its line",
         "The attribute is formatted around it, like one that doesn't fit. When that would lose "
         "the comment, the attribute is kept as written.",
         """
#[derive(Debug, // why
    Clone)]
struct S;
"""),
    ]),
    ("Where clauses and signatures", [
        ("`where` on the header line for one short bound",
         "Short means at most 50 characters (`T: …` included) and at most 5 components (names, "
         "paths and lifetimes), and the line fits. Otherwise a block: a blank line after the "
         "header, the bounds one per line with `:` and `,` aligned (no comma after a single "
         "bound), and a blank line before `{` (`where_aligned_block`).",
         """
impl<Event> Pharos<Event> where Event: 'static + Clone + Send {
    fn f() {}
}

impl<T> CustomSpawnHandle for T where T: SpawnHandle<String> + SpawnHandle<u8> + Send + Sync {}

impl<A, M> Address<M> for Addr<A> where A: Handler<M> + 'static, M: Message {
    fn f() {}
}
"""),
        ("`where` on the header line for impls that are alike",
         "An impl like the one next to it, the same shape of trait and bounds with other names, "
         "keeps its `where` on the header line, all bounds, when the line fits in 120 columns.",
         """
impl<R, T> SpawnBlocking<R> for &T where T: SpawnBlocking<R>, R: Send + 'static {
    fn f() {}
}

impl<R, T: SpawnBlocking<R>> SpawnBlocking<R> for Box<T> where T: SpawnBlocking<R>, R: Send + 'static {
    fn f() {}
}
"""),
        ("One-line impls that are alike align",
         "Consecutive one-line impls with a `where` clause align their `for`, `where` and `{}`. An "
         "impl joins the group of the one before it when it implements the same trait or is for the "
         "same type; groups are set apart by a blank line and align on their own.",
         """
impl<T> Custom for T where T: SpawnHandle<String> + SpawnHandle<u8> + Send + Sync {}
impl<T> CustomLonger for T where T: SpawnHandle<String> + SpawnHandle<u16> + Send + Sync {}

impl<T> TokioIo for Instrumented<T> where T: TokioIo {}
impl<T> YieldNow for WithDispatch<T> where T: YieldNow {}
"""),
        ("A bound name much longer than the others is not aligned",
         "When two names differ in length by 20 characters or more, the outlier keeps its `:` "
         "and the others align; the commas still align.",
         """
impl<T, M> Sink<M> for Wrapper<T>
where
    T: Sink<M> + Unpin,
    M: Message,
    <T as Sink<M>>::Error: std::error::Error + Send + Sync + 'static,
{
    fn f() {}
}
"""),
        ("A long signature breaks before `->`",
         "The return type goes on the next line after a blank line, starting with `->` "
         "(`fn_return_next_line`).",
         """
impl<Event> Pharos<Event> {
    pub async fn observe_shared(&self, options: ObserveConfig<Event>) -> Result<Events<Event>, <Self as Observable<Event>>::Error> {
        todo!()
    }
}
"""),
        ("Parameters that don't fit: one per line, in columns",
         "`(` and `)` on their own lines, `:` and `,` aligned, then `-> Type` with no blank line. "
         "A leading `&` or `*` has its own column, a lifetime or `mut` a second one, the types a "
         "third.",
         """
impl Peer {
    pub fn err_ctx(addr: &WeakAddr<Self>, sid: impl Into<Option<ServiceID>>, context: impl Into<Option<String>>, name: &'static str) -> PeerErrCtx {
        todo!()
    }
}
"""),
    ]),
    ("Line width", [
        ("A long `let` breaks after `=`",
         "With a blank line before the value (`rhs_next_line_blank`). The statement then gets 2 "
         "blank lines around it.",
         """
fn f() {
    let a = 1;
    let (mut peer, peer_mb, peer_addr) = CborWF::create_peer(name, socket, 1024, 1024, exec.clone(), None, delay).expect("spawn peer");
    let b = 2;
}
"""),
        ("A chain nested two calls deep splits from 57 characters",
         "Like a call's arguments, so the line does not end in `) ) ),`.",
         """
fn f() {
    Box::new(future::ok(Response::builder().status(StatusCode::NOT_FOUND).body(Body::empty()).unwrap()))
}
"""),
    ]),
    ("`use` statements", [
        ("One line when it fits",
         "Tight `::`, spaces inside the braces (`use_aligned_block`).",
         """
use crate::{import::*, ActorBuilder, ActorInfo, WeakAddr};
"""),
        ("Otherwise a block in aligned columns",
         "`::` before the list is spaced as a column separator, `}` and `,` align. Imports are "
         "sorted: `self` and `import::*` first, then snake_case, CamelCase and UPPER_CASE names. "
         "Braces around a single item are removed, unless another aligned row has a list of "
         "several items: then it keeps them, so the lists line up. A long list repeats its root "
         "on several rows, split evenly.",
         """
use {
    futures::executor::block_on,
    std::{error::Error, num::NonZeroUsize, thread},
    thespis::*,
    pharos::{Events, Observable, ObserveConfig, PharErr, Pharos, SharedPharos, Filter, Channel},
    std::{fmt, error::Error as ErrorTrait, ops::Deref, any::type_name, task::{Poll, Context}, pin::Pin, future::Future, sync::Arc},
};
"""),
        ("Nested blocks for a root with many rows",
         "A root that would need 3 rows or more becomes `prefix::` with a block of rows; 2 rows "
         "too when the root has several segments or the list has renames. `as` aligns.",
         """
use {
    futures::channel::mpsc::{self, Sender as FutSender, UnboundedSender as FutUnboundedSender, Receiver as FutReceiver, UnboundedReceiver as FutUnboundedReceiver},
    std::fmt,
};
"""),
        ("Comments and blank lines between entries",
         "They are kept and end an alignment group.",
         """
use {
    std::fmt,
    std::sync::Arc,

    // Our own crates.
    thespis::*,
    thespis_impl::{Addr, Mailbox},
};
"""),
        ("Runs of one-line `mod` and `use` items",
         "Two or more consecutive one-line items are laid out together: keywords line up behind "
         "the visibility, the `;` of `mod` items aligns, `use` items become `path :: rest ;` rows.",
         """
mod peer_event;
pub mod request_error;

pub use peer_err::{PeerErr, PeerErrCtx};
use request_error::RequestError;
pub use response::Response;
"""),
    ]),
]


INTRO = """# Structural formatting

Structural formatting is a set of formatting rules implemented in this fork of rustfmt. It is the
style of the crates of its author (thespis, pharos, ws_stream_tungstenite, async_executors, …):
contributors can format their changes with it.

**Formatting reflects the structure of the code, for readability.** Related things are visually
grouped, separate units are visually separated, and lines with the same structure line up so that
the differences between them stand out. Symbols that define structure go at the start of a line,
where they are visible: `->`, `where`, `.method()`, `=>`.

The output does not depend on how the input was laid out (`normalize_input`): the input is
reduced to its tokens and comments first, so blank lines, line breaks and spaces come from the rules
alone. Code that rustfmt does not format is kept as written: the bodies of `macro_rules!` and of
macros called with braces, items under `#[rustfmt::skip]`, and anything rustfmt fails to format
(a macro it cannot parse, a statement whose comments it would lose).

## Using it

Build the fork and run it with the configuration in `tests/config/structural_formatting.toml`:

```sh
cargo build --release
style/rustfmt-fork --config-path tests/config/structural_formatting.toml src/lib.rs
```

`style/rustfmt-fork` runs the release build with the libraries of the toolchain the repository
pins.

To format whole crates with `cargo fmt`, install the fork with `style/install.sh`. It builds it and
puts it in `~/.local/lib/rustfmt-structural`, out of `PATH`, with wrappers that find the
toolchain's libraries. Then, in a crate:

```sh
fork=~/.local/lib/rustfmt-structural
RUSTFMT=$fork/rustfmt $fork/cargo-fmt fmt -- \
   --config-path <this repo>/tests/config/structural_formatting.toml --config skip_children=false
```

The configuration sets `skip_children` for formatting single files; `cargo fmt` passes only the
crate roots and needs it off to follow `mod x;`. The options of structural formatting are listed in `Configurations.md`; the detailed
requirements and the decisions behind them are in `style/STYLE.md`.

## The rules

Each rule shows an example as stock rustfmt formats it, then with structural formatting. Both are
generated from the same input by `style/rules_doc.py`, which writes this file. The structural
examples are indented with tabs, as the formatter writes them: set any tab width in your viewer.
"""


def main():
    with tempfile.TemporaryDirectory() as tmp:
        empty = os.path.join(tmp, "rustfmt.toml")
        open(empty, "w").close()
        out = [INTRO]
        for n, (section, rules) in enumerate(RULES, 1):
            out.append(f"\n## {n}. {section}\n")
            for m, (title, text, src) in enumerate(rules, 1):
                src = textwrap.dedent(src).lstrip("\n")
                out.append(f"\n### {n}.{m} {title}\n\n{text}\n\n")
                out.append("Stock rustfmt:\n\n" + block(stock(src, empty)) + "\n")
                ours = fork(src)
                out.append("Structural formatting:\n\n" + block(ours))
                if n == 1 and m == 1:
                    marked = ours.replace("\t", "→")
                    out.append("\nThe same, with each tab shown as `→`: the tabs give the depth, the "
                               "spaces after them do the aligning.\n\n" + block(marked))
    open(OUT, "w").write("".join(out))
    print(OUT)


if __name__ == "__main__":
    main()

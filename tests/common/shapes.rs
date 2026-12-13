//! The apply's shapes: a generator over what the apply does, each shape a file set built from `n` with
//! the result its entry `b` reads to, and the clock that times one. A shape is a writer (`Writer`), a thing it writes
//! (`Thing`), what that lands on (`Lands`) and the axis scaled by `n` (`Axis`, the shape's family). The generator
//! builds the product and leaves out each combination the format refuses or that names nothing, with its reason
//! (`LeftOut`). Beside the product, a shape of its own for each scan found by reading
//! that no shape of the product reaches at size ((a) to (g), then (h) and (i), (j) on, each said in its doc): `Reach`,
//! in the family of the axis it scales.
//! `tests/apply.rs` and `tests/limits.rs` include this file by `#[path]`; it is not a module of `common/mod.rs`,
//! which `diff/`'s tests include and which need none of it.

#![allow(dead_code, reason = "the test binary that includes the module uses some of it")]
#![allow(clippy::panic, clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing)]

use std::fmt::Write as _;
use std::time::Duration;

use scofflaw::{Limits, Read, Schema, read, read_owned};

use crate::common::{best_of_five_checked, named_body, wide_body};

/// A schema that knows every part and no field list: a part of any name reads, and a `stacking.scaffold` rule over a
/// field of it is taken unchecked (`parts_N`; a part the schema lists no fields
/// for). Its caps are the defaults but for `Limits::line_parts`, raised to `ROOMY_LINE`: the shapes scale one line to
/// tens of thousands of parts to time the apply, which the default refuses.
pub struct EveryPart;

/// The `Limits::line_parts` the shapes read by: past the widest line a shape builds at the sizes the tests time.
pub const ROOMY_LINE: usize = 10_000_000;

impl Schema for EveryPart {
    fn knows(&self, _: &str) -> bool {
        true
    }

    fn fields(&self, _: &str) -> Option<&[String]> {
        None
    }

    fn limits(&self) -> Limits {
        let mut limits = Limits::default();
        limits.line_parts = ROOMY_LINE;
        limits
    }
}

/// A schema as `EveryPart` but for the caps, raised past what the nesting inputs need (`review_inputs`):
/// `Limits::mixins` (the fan-out at its largest has `b` take a group of mixins past the default), `Limits::mixin_depth`
/// (the chain of mixins nests as deep as it is long) and `Limits::line_mixins` (the chain's and the fan-out's `b` take
/// more distinct mixins than the default), with `EveryPart`'s `Limits::line_parts`. Only `nest_review` reads by it.
pub struct Roomy;

impl Schema for Roomy {
    fn knows(&self, _: &str) -> bool {
        true
    }

    fn fields(&self, _: &str) -> Option<&[String]> {
        None
    }

    fn limits(&self) -> Limits {
        let mut limits = Limits::default();
        limits.mixins = 1_024;
        limits.mixin_depth = 10_000;
        limits.line_mixins = 100_000;
        limits.line_parts = ROOMY_LINE;
        limits
    }
}

/// What `n` scales: a shape's family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    /// `n` parts of one field, `P0(x: v)` to `P{n-1}(x: v)`.
    Parts,
    /// One part of `n` fields, `Wide(f0: v, ..)`.
    Fields,
    /// `n` `uses` verbs, `v0` to `v{n-1}`.
    Verbs,
    /// `n` drops of the parts `P0` to `P{n-1}`, a part `Keep(x: 1)` left.
    Drops,
    /// `n` `stacking.scaffold` rules over the `n` fields of `Wide`.
    Rules,
    /// `n` small entries over one parent, each the taker `b` is (one part, field, verb or drop).
    Entries,
    /// `n` takers, or `n` fields, or `n` leaf overwrites, under a nesting of mixins held at a fixed depth: the
    /// generator scales what is under a nesting, never the nesting past 64.
    Nest,
}

pub const AXES: [Axis; 7] =
    [Axis::Parts, Axis::Fields, Axis::Verbs, Axis::Drops, Axis::Rules, Axis::Entries, Axis::Nest];

/// What the writer writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thing {
    /// A whole part.
    Part,
    /// An overwrite of a part's fields.
    Overwrite,
    /// A drop of an inherited part.
    Drop,
    /// A `uses` verb.
    Uses,
    /// A whole part, with a `stacking.scaffold` rule over each of its fields.
    RuledPart,
    /// An overwrite, with a `stacking.scaffold` rule over each of its fields.
    RuledOverwrite,
}

/// Who writes it, for the taker `b`. Each writer, in the order it is laid, writes the next number after the base's `0`:
/// the one writer `1`; two mixins `1` and `2`, and the taker's own write of the same names after them `3`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Writer {
    /// The taker's own line.
    Own,
    /// Its parent by `from`, `w`.
    Parent,
    /// A mixin's own line, `m`.
    Mixin,
    /// What a mixin `m` inherited from its parent `p`, laid by gap fill.
    Inherited,
    /// Two mixins, `m1` and `m2`.
    TwoMixins,
    /// Two mixins and the taker's own overwrite (own drop, own verbs) of the same names.
    TwoMixinsOwn,
}

/// What the write lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lands {
    /// Nothing of those names.
    New,
    /// The same names, from the base `a` (`0`), so it replaces.
    Same,
    /// Overwrites of them (`9`, from the abstract `o`, taken first) held pending; an overwrite written so is held in
    /// the abstract `c` and laid by `b`, from `a`, taking `c`.
    Pending,
    /// For an overwrite: a taker that is abstract (`c`) and holds it pending, laid by `b`, from `a`, taking `c`.
    AbstractPending,
}

const THINGS: [Thing; 6] =
    [Thing::Part, Thing::Overwrite, Thing::Drop, Thing::Uses, Thing::RuledPart, Thing::RuledOverwrite];
const WRITERS: [Writer; 6] =
    [Writer::Own, Writer::Parent, Writer::Mixin, Writer::Inherited, Writer::TwoMixins, Writer::TwoMixinsOwn];
const LANDS: [Lands; 4] = [Lands::New, Lands::Same, Lands::Pending, Lands::AbstractPending];

/// The value pending overwrites write.
const PENDING: u32 = 9;

/// One shape of the generator: one of the product, or the shape of a scan the product does not reach, whose files and
/// result are its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Product(Product),
    Reach(Reach),
}

/// A shape of the product: what `n` scales, what the writer writes, who writes it and what it lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Product {
    pub axis: Axis,
    pub thing: Thing,
    pub writer: Writer,
    pub lands: Lands,
}

/// An entry's list a shape writes into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    Parts,
    Overwrites,
    Drop,
    Uses,
}

impl List {
    /// The list's field in an entry.
    fn key(self) -> &'static str {
        match self {
            List::Parts => "parts",
            List::Overwrites => "overwrites",
            List::Drop => "drop",
            List::Uses => "uses",
        }
    }
}

/// The scans found by reading, each past linear on its own axis and reached at size by no shape of the product
/// ((a) to (g), read at an earlier version; each doc names the code that does the work now and what that version
/// scanned there). Each is one shape, its family the axis it scales.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// (a) A mixin's own mixin's inherited parts: `b` takes `m`, which takes `q`, which is from `p`, which writes the
    /// `n` parts. `m` holds them by gap fill, so `b` lays each by `lay_on`'s run (`lay_parts`, a part held by gap fill
    /// landing only into a gap), where the earlier version scanned `b`'s parts for each.
    FilledFromAMixinsMixin,
    /// (b) Rules over `n` parts of one field: a rule for each `P{i}.x`, `b` from `a` (the `n` parts) taking `m` (the
    /// `n` parts again), so each of `n` groups is ruled: the stack's origin fields (`stacked`, swept out and put in
    /// once), `Inherited::by`'s lookup of the parts and `Rules::rule`'s of the rules, each a scan in the earlier
    /// version.
    RulesOverParts,
    /// (c) A stack over an inherited line holding `n` overwritten fields: `w`, from `a` (`Wide` of `n` fields),
    /// overwrites every field with `5`, and `b`, from `w`, takes `m`, whose overwrite of every field each rule stacks:
    /// `Inherited::by`'s lookup of the overwritten fields, a scan in the earlier version.
    StackedOverAnOverwrittenLine,
    /// (d) The stack's append side (`stack`'s `write_field` of a ruled field the part lacks): `m1` writes `Wide` with
    /// the fields `f{i}`, `m2` with the fields `g{i}`, each ruled, so `b`'s `Wide` (`m2`'s) lacks each `f{i}` and the
    /// stack appends it.
    RuledFieldsAppended,
    /// (e) The gap run's origin fields and its `origins.dropped` retain (`lay_parts`): `p`, from `a`, overwrites each
    /// of the `n` parts; `d`, from `a`, drops them all; `b`, from `d`, takes `m`, which is from `p`, so each part is a
    /// gap `b` fills from a line that overwrote it, over a list of `n` dropped; the earlier version filtered the origin
    /// fields and the dropped list once a part.
    GapsFromAnOverwrittenLineOverDrops,
    /// (f) The pending overwrites for each part a mixin lays whole, which `take_out` sweeps once for the run and
    /// the earlier version scanned for each part: the abstract `c` takes `o`, whose overwrites of the `n` parts `Q{i}`
    /// it holds pending, then `m`, whose `n` parts `P{i}` it lays over them; `b`, from `a` (the `Q{i}`), takes `c`.
    PartsOverPendingOverwrites,
    /// (g) Rules naming none of the fields touched (`stack`'s `clashes_or_stacks`, which asks `Rules::rule` of every
    /// group, where the earlier version scanned every rule for every group): a rule for each `Other.f{i}`, and `b`
    /// taking `m`, which writes `Wide` of `n` fields.
    RulesNamingNoFieldTouched,
    /// (h) The stack's single write over a `Step` ladder of quoted rungs: `a` holds `Wide`
    /// of `n` fields at `"lo"`, `m` overwrites each with `"hi"`, each field ruled by a `Step` over `"lo"`, `"mid"`
    /// and `"hi"`, and `b`, from `a`, takes `m`: a part the taker holds, whose `n` ruled values are quoted text,
    /// written once by `Values::write` and not by a walk a field.
    StepQuotedRungsHeld,
    /// (i) The same ruled overwrites held for a part still to come: `c`, abstract, takes `m`, and holds the stacked
    /// `"hi"` of each field as one patch; `b`, from `a`, takes `c`.
    StepQuotedRungsPending,
    /// (j) A chain at its depth: 64 mixins, each taking the one before (`m0` holding the
    /// part `Base`), taken by `n` entries each writing `K`. Nothing past the depth scales, so each taker's walk of the
    /// chain is the same 64 mixins.
    Chain,
    /// (k) The same, a diamond: 8 levels of two mixins, each taking both of the level before, taken by `n` entries each
    /// writing `K`. Each taker's line holds each mixin once (`Taken`), where the earlier version held a copy for each
    /// path to it.
    Diamond,
    /// (l) The pending overwrites through a chain: `a` holds `Wide` of `n` fields at `0`, 8 mixins in a chain each
    /// overwrite the `n / 8` fields whose number is theirs modulo 8 (fewer mixins where `n` is under 8) to `1`, and
    /// `b`, from `a`, takes the last: `n` overwrites held pending, by a nesting 8 deep.
    PendingThroughAChain,
    /// (m) A fan-out held under the cap on a line's mixins (`x11_fanout`; `Limits::line_mixins`): 64
    /// abstract mixins `s0` to `s63` (fewer where `n` is under 64) each overwriting the fields of `Wide` whose number
    /// is theirs modulo 64 to `1`, so `n` overwrites are held pending, taken 4 at a time by mixins, which are taken 4
    /// at a time again, by the 4 of those `b`, from `a` (`Wide` of `n` fields at `0`) takes: three levels, the
    /// distinct mixins `FANOUT_LEAVES` counts. A larger one is two levels to 4,096 mixins and one taker of 256
    /// mixins at 16,384, which the caps on a taker's mixins and a line's refuse at their defaults; `nest_review` reads
    /// it by `Roomy`.
    Fanout,
    /// (n) One `Step` rule over `Wide.f0` whose ladder holds `n` rungs `r0` to `r{n-1}` (the neutral the last),
    /// and `n` entries from `a` (`Wide(f0: r{n-1})`) each taking `m` (which overwrites `f0` to `r{n-1}`): each entry
    /// stacks one field by the ladder, the position of a rung found in the rule's map of its rungs (`Ruled::rungs`),
    /// where the earlier version scanned the ladder, `n` long.
    Ladder,
    /// (o) `n` entries from `a` (`Wide` of `n` fields at `0`) each taking `m`, whose parent `p` overwrote
    /// every field to `1`: each entry holds `Wide` from `a`, the gap fill lays nothing, and `p`'s line holds `n`
    /// origin fields.
    OverWide,
    /// (p) One field name written `n` times in a part (`Wide(f0: 0, f0: 0, ..)`), in `a`'s and in the mixin
    /// `m1`'s, `b` from `a` taking `m1`.
    DupName,
    /// (q) `takers_over_nest`: `NEST_LEAVES` abstract leaf mixins with no part, taken 64 at a time by mixins, and
    /// again 64 of those at a time while more than one is left, so one top mixin holds all the leaves in `taken`; and
    /// `n` entries each taking the top and writing `K`. The nest is held under the cap on a line's mixins
    /// (`Limits::line_mixins`; `NEST_LEAVES` says by how much, and `DEEP_SET` for (y)), and does not grow with
    /// `n`: a taker that copies the top's whole set costs the nest's width, the same at every `n`.
    Takers,
    /// (r) The takers' one mixin `m` has the top as its parent, so what `m` gives its takers is
    /// the top's whole set and `m` itself.
    TakersMixinFromTop,
    /// (s) Each taker has a parent `a` that took one small mixin `z`, and takes the top.
    TakersFromParent,
    /// (t) Each taker takes the top, then one small mixin `z`.
    TakersTopThenSmall,
    /// (u) Each taker takes one small mixin `z`, then the top.
    TakersSmallThenTop,
    /// (v) Two nests that share nothing, each of `NEST_LEAVES / 2` leaves under its top, every
    /// taker taking both tops (two sets neither of which rests on the other).
    TakersTwoNests,
    /// (w) Eight nests of `NEST_LEAVES / 8` leaves each, every taker taking all eight tops.
    TakersEightNests,
    /// (x) The takers' small mixin `z`, then the mixin `m` whose parent is the top.
    TakersSmallThenMixinFromTop,
    /// (y) A set `DEEP_SET` layers deep (that many parents, each taking one
    /// leaf, a mixin `M` from the last) and `DEEP_SET` mixins each over those leaves; every taker takes `M`, then the
    /// mixins, the unions `Taken`'s doc bounds, and a line holds the distinct mixins `DEEP_SET` counts. A taker costs
    /// some 10 ms in a debug build, so `n / DEEP_SET_SCALE` of them are made (one at least): the family's debug run
    /// stays under 60 s.
    TakersDeepSetThenMixinsOverItsLeaves,
    /// (z) `pending_diamond_entries`: the diamond (k) with each of its mixins holding
    /// a pending overwrite, `a` the part `P` they overwrite, and `n` entries from `a` each taking the top two. A taker
    /// meets each pending patch of the level below by both its mixins, so a list that kept every copy doubled a level:
    /// 2^8 copies of the bottom's.
    PendingDiamond,
}

const REACHES: [Reach; 26] = [
    Reach::FilledFromAMixinsMixin,
    Reach::RulesOverParts,
    Reach::StackedOverAnOverwrittenLine,
    Reach::RuledFieldsAppended,
    Reach::GapsFromAnOverwrittenLineOverDrops,
    Reach::PartsOverPendingOverwrites,
    Reach::RulesNamingNoFieldTouched,
    Reach::StepQuotedRungsHeld,
    Reach::StepQuotedRungsPending,
    Reach::Chain,
    Reach::Diamond,
    Reach::PendingDiamond,
    Reach::PendingThroughAChain,
    Reach::Fanout,
    Reach::Ladder,
    Reach::OverWide,
    Reach::DupName,
    Reach::Takers,
    Reach::TakersMixinFromTop,
    Reach::TakersFromParent,
    Reach::TakersTopThenSmall,
    Reach::TakersSmallThenTop,
    Reach::TakersTwoNests,
    Reach::TakersEightNests,
    Reach::TakersSmallThenMixinFromTop,
    Reach::TakersDeepSetThenMixinsOverItsLeaves,
];

/// A combination the generator leaves out, and why: `refused`, when the format refuses it, is the text of the fault
/// the read gives it, seen by `every_apply_shape_reads_as_it_expects_at_a_small_size`; `None` when it names nothing.
#[derive(Clone, Copy, Debug)]
pub struct LeftOut {
    pub shape: Product,
    pub reason: &'static str,
    pub refused: Option<&'static str>,
}

/// What `b` reads to: its part count, clash count and verb count, and the end of its last part's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expect {
    pub parts: usize,
    pub clashes: usize,
    pub verbs: usize,
    pub last: String,
}

/// The shapes of `axis` the generator builds, and those it leaves out.
pub fn generated(axis: Axis) -> (Vec<Shape>, Vec<LeftOut>) {
    let (mut built, mut left) = (Vec::new(), Vec::new());
    for thing in THINGS.into_iter().filter(|&thing| scales(axis, thing)) {
        for writer in WRITERS {
            for lands in LANDS {
                let shape = Product { axis, thing, writer, lands };
                match left_out(shape) {
                    Some((reason, refused)) => left.push(LeftOut { shape, reason, refused }),
                    None => built.push(Shape::Product(shape)),
                }
            }
        }
    }
    for reach in REACHES.into_iter().filter(|reach| reach.axis() == axis) {
        built.push(Shape::Reach(reach));
    }
    (built, left)
}

/// Whether `axis` scales `thing`.
fn scales(axis: Axis, thing: Thing) -> bool {
    match axis {
        Axis::Parts | Axis::Fields => matches!(thing, Thing::Part | Thing::Overwrite),
        Axis::Verbs => thing == Thing::Uses,
        Axis::Drops => thing == Thing::Drop,
        Axis::Rules => matches!(thing, Thing::RuledPart | Thing::RuledOverwrite),
        Axis::Entries => matches!(thing, Thing::Part | Thing::Overwrite | Thing::Drop | Thing::Uses),
        Axis::Nest => false,
    }
}

fn overwrite_like(thing: Thing) -> bool {
    matches!(thing, Thing::Overwrite | Thing::RuledOverwrite)
}

fn whole_part(thing: Thing) -> bool {
    matches!(thing, Thing::Part | Thing::RuledPart)
}

/// Why `shape` is left out, and the fault the read gives it when the format refuses it.
fn left_out(shape: Product) -> Option<(&'static str, Option<&'static str>)> {
    let Product { thing, writer, lands, .. } = shape;
    if lands == Lands::AbstractPending && !overwrite_like(thing) {
        return Some((
            "only an overwrite is held pending by an abstract taker: a part, a drop or a verb is laid when written",
            None,
        ));
    }
    if lands == Lands::Pending && thing == Thing::Uses {
        return Some(("a verb is never held pending: a `uses` verb is written whole", None));
    }
    if lands == Lands::Pending && thing == Thing::Drop {
        return Some((
            "a drop takes out a part the line holds: under an overwrite still pending the line holds no part",
            None,
        ));
    }
    if lands == Lands::New && overwrite_like(thing) {
        return Some((
            "an overwrite of a part nothing below the taker holds",
            Some("which nothing above it has"),
        ));
    }
    if lands == Lands::New && thing == Thing::Drop {
        return Some(("a drop of what the line does not inherit", Some("which it does not inherit")));
    }
    if thing == Thing::Drop && writer == Writer::TwoMixinsOwn {
        return Some((
            "the taker's own drop of what its mixins dropped: a drop of what the line does not inherit",
            Some("which it does not inherit"),
        ));
    }
    if lands == Lands::Pending && whole_part(thing) && writer != Writer::Inherited {
        return Some((
            "a whole part laid over an overwrite still pending for it erases it (R4); only gap fill lands under one",
            Some("which erases"),
        ));
    }
    None
}

impl Shape {
    /// The product's name (`Product::name`); for a reach, `axis.item3x.what` (the first nine), or `axis.what.how` (the
    /// rest).
    pub fn name(&self) -> String {
        match self {
            Shape::Product(product) => product.name(),
            Shape::Reach(reach) => format!("{:?}.{}", reach.axis(), reach.slug()).to_lowercase(),
        }
    }

    /// The shape's files at `n`: its entries, and its stacking rules when it has them.
    pub fn files(&self, n: usize) -> Vec<(String, String)> {
        match self {
            Shape::Product(product) => product.files(n),
            Shape::Reach(reach) => reach.files(n),
        }
    }

    /// What `b` reads to at `n`.
    pub fn expect(&self, n: usize) -> Expect {
        match self {
            Shape::Product(product) => product.expect(n),
            Shape::Reach(reach) => reach.expect(n),
        }
    }
}

impl Product {
    /// `axis.thing.writer.lands`, in the words of the four enums.
    pub fn name(&self) -> String {
        format!("{:?}.{:?}.{:?}.{:?}", self.axis, self.thing, self.writer, self.lands).to_lowercase()
    }

    /// How many names a write holds, and how many takers the file has.
    fn sizes(&self, n: usize) -> (usize, usize) {
        if self.axis == Axis::Entries { (1, n) } else { (n, 1) }
    }

    /// Whether the names are fields of `Wide` rather than parts `P{i}`.
    fn wide(&self) -> bool {
        matches!(self.axis, Axis::Fields | Axis::Rules)
    }

    /// The `k` names written with `v`, as `list` holds them.
    fn items(&self, list: List, k: usize, v: u32) -> String {
        match list {
            List::Uses => {
                (0..k).map(|i| format!("(verb: \"v{i}\", do: [Hit({v})])")).collect::<Vec<_>>().join(", ")
            }
            List::Drop => drops_of(k),
            _ if self.wide() => format!("Wide({})", wide_body(k, v)),
            _ => parts_of("P", k, v),
        }
    }

    /// The list the writer's thing goes in.
    fn list(&self) -> List {
        match self.thing {
            Thing::Part | Thing::RuledPart => List::Parts,
            Thing::Overwrite | Thing::RuledOverwrite => List::Overwrites,
            Thing::Drop => List::Drop,
            Thing::Uses => List::Uses,
        }
    }

    /// The list the taker's own write of the same names goes in, after two mixins.
    fn own_list(&self) -> List {
        match self.thing {
            Thing::Drop => List::Drop,
            Thing::Uses => List::Uses,
            _ => List::Overwrites,
        }
    }

    /// The mixins the writer is, in order.
    fn mixins(&self) -> &'static [&'static str] {
        match self.writer {
            Writer::Own | Writer::Parent => &[],
            Writer::Mixin | Writer::Inherited => &["m"],
            Writer::TwoMixins | Writer::TwoMixinsOwn => &["m1", "m2"],
        }
    }

    /// The shape's files at `n`: its entries, and its stacking rules when it has them.
    pub fn files(&self, n: usize) -> Vec<(String, String)> {
        let (k, takers) = self.sizes(n);
        let (list, thing) = (self.list(), self.thing);
        let drop = thing == Thing::Drop;
        // An overwrite under a pending lands is held in the abstract `c`, which `b` takes.
        let held = overwrite_like(thing) && matches!(self.lands, Lands::Pending | Lands::AbstractPending);
        let based = held || self.lands == Lands::Same;
        let mut entries: Vec<Entry> = Vec::new();
        if based {
            let mut base = Entry::new("a", self.writer != Writer::Own);
            let base_key = if thing == Thing::Uses { List::Uses } else { List::Parts };
            let mut items = self.items(base_key, k, 0);
            if drop {
                items.push_str(", Keep(x: 1)");
            }
            base.fields.push((base_key, items));
            entries.push(base);
        }
        if self.lands == Lands::Pending {
            let mut o = Entry::new("o", true);
            o.fields.push((List::Overwrites, self.items(List::Overwrites, k, PENDING)));
            entries.push(o);
        }
        // A drop is written by an entry that inherits the base.
        let below = |e: &mut Entry| {
            if drop && based {
                e.from = Some("a".to_string());
            }
        };
        match self.writer {
            Writer::Own => {}
            Writer::Parent => {
                let mut w = Entry::new("w", true);
                if self.lands == Lands::Same {
                    w.from = Some("a".to_string());
                }
                if self.lands == Lands::Pending && whole_part(thing) {
                    w.with.push("o".to_string());
                }
                w.fields.push((list, self.items(list, k, 1)));
                entries.push(w);
            }
            Writer::Mixin => {
                let mut m = Entry::new("m", true);
                below(&mut m);
                m.fields.push((list, self.items(list, k, 1)));
                entries.push(m);
            }
            Writer::Inherited => {
                let mut p = Entry::new("p", true);
                below(&mut p);
                p.fields.push((list, self.items(list, k, 1)));
                entries.push(p);
                let mut m = Entry::new("m", true);
                m.from = Some("p".to_string());
                entries.push(m);
            }
            Writer::TwoMixins | Writer::TwoMixinsOwn => {
                for (id, v) in [("m1", 1), ("m2", 2)] {
                    let mut m = Entry::new(id, true);
                    below(&mut m);
                    m.fields.push((list, self.items(list, k, v)));
                    entries.push(m);
                }
            }
        }
        // The taker of the writer: `c` when the overwrite is held, else each `b`.
        let mut taker = Entry::new("b", false);
        if self.writer == Writer::Parent {
            taker.from = Some("w".to_string());
        } else if self.lands == Lands::Same && (!drop || self.writer == Writer::Own) {
            taker.from = Some("a".to_string());
        }
        if self.lands == Lands::Pending && !(self.writer == Writer::Parent && whole_part(thing)) {
            taker.with.push("o".to_string());
        }
        taker.with.extend(self.mixins().iter().map(|m| (*m).to_string()));
        if thing == Thing::Uses {
            taker.fields.push((List::Parts, "K(x: 1)".to_string()));
        }
        match self.writer {
            Writer::Own => taker.fields.push((list, self.items(list, k, 1))),
            Writer::TwoMixinsOwn => taker.fields.push((self.own_list(), self.items(self.own_list(), k, 3))),
            _ => {}
        }
        let takers_from = |entries: &mut Vec<Entry>, taker: &Entry| {
            for i in 0..takers {
                let mut b = taker.clone();
                b.id = if i + 1 == takers { "b".to_string() } else { format!("e{i}") };
                entries.push(b);
            }
        };
        if held {
            taker.id = "c".to_string();
            taker.is_abstract = true;
            if self.writer != Writer::Parent {
                taker.from = None;
            }
            entries.push(taker);
            let mut b = Entry::new("b", false);
            b.from = Some("a".to_string());
            b.with.push("c".to_string());
            takers_from(&mut entries, &b);
        } else {
            takers_from(&mut entries, &taker);
        }
        let mut text = String::from("[\n");
        for entry in &entries {
            entry.write(&mut text);
        }
        text.push(']');
        let mut files = vec![("shape.scaffold".to_string(), text)];
        if matches!(thing, Thing::RuledPart | Thing::RuledOverwrite) {
            files.push(rules_file((0..k).map(|i| ("Wide".to_string(), format!("f{i}")))));
        }
        files
    }

    /// What `b` reads to at `n`.
    pub fn expect(&self, n: usize) -> Expect {
        let (k, _) = self.sizes(n);
        let Product { thing, writer, lands, .. } = *self;
        let ruled = matches!(thing, Thing::RuledPart | Thing::RuledOverwrite);
        let held = overwrite_like(thing) && matches!(lands, Lands::Pending | Lands::AbstractPending);
        let named = |v: u32| {
            if self.wide() { format!("f{}: {v})", k - 1) } else { format!("P{}(x: {v})", k - 1) }
        };
        match thing {
            Thing::Drop => Expect { parts: 1, clashes: 0, verbs: 0, last: "Keep(x: 1)".to_string() },
            Thing::Uses => Expect { parts: 1, clashes: 0, verbs: k, last: "K(x: 1)".to_string() },
            _ => {
                // The value the last name holds: the last writer's, a pending `9` laid after it, or the base's `0`
                // where nothing lands; under a rule `Add`, the sum of what the mixins of the one taking them gave
                // (`o` among them when it is taken; a part laid by gap fill is not stacked), the inherited `0` first.
                let pending_ruled = ruled && held && lands == Lands::Pending;
                let v = match writer {
                    Writer::Mixin if pending_ruled => PENDING + 1,
                    Writer::Inherited if pending_ruled => PENDING,
                    Writer::TwoMixins if pending_ruled => PENDING + 3,
                    Writer::TwoMixins if ruled => 3,
                    Writer::Own | Writer::Mixin => 1,
                    Writer::Parent if held && lands == Lands::Pending => PENDING,
                    Writer::Parent if held => 0,
                    Writer::Parent => 1,
                    Writer::Inherited if lands == Lands::Same => 0,
                    Writer::Inherited if lands == Lands::Pending && whole_part(thing) => PENDING,
                    Writer::Inherited => 1,
                    Writer::TwoMixins => 2,
                    Writer::TwoMixinsOwn => 3,
                };
                let clashes =
                    if matches!(writer, Writer::TwoMixins | Writer::TwoMixinsOwn) && !held { k } else { 0 };
                let parts = if self.wide() { 1 } else { k };
                Expect { parts, clashes, verbs: 0, last: named(v) }
            }
        }
    }
}

/// The `n` parts `{name}0(x: value)` to `{name}{n-1}(x: value)`, as an entry's list.
fn parts_of(name: &str, n: usize, value: u32) -> String {
    (0..n).map(|i| format!("{name}{i}(x: {value})")).collect::<Vec<_>>().join(", ")
}

/// The `n` drops `"P0"` to `"P{n-1}"`, as an entry's list.
fn drops_of(n: usize) -> String {
    (0..n).map(|i| format!("\"P{i}\"")).collect::<Vec<_>>().join(", ")
}

/// The `n` fields `f0` to `f{n-1}`, each the quoted text `word`, as a `Wide` part's body.
pub fn quoted_body(n: usize, word: &str) -> String {
    (0..n).map(|i| format!("f{i}: \"{word}\"")).collect::<Vec<_>>().join(", ")
}

/// A `stacking.scaffold` of a `Step` rule for each of `Wide`'s `n` fields `f0` to `f{n-1}`, its ladder the quoted rungs
/// `"lo"`, `"mid"` and `"hi"` (each rung the text with its quotes, which is what a part holds) and its neutral `"mid"`.
fn quoted_step_rules(n: usize) -> (String, String) {
    let ladder = r#"["\"lo\"", "\"mid\"", "\"hi\""]"#;
    let rules: String = (0..n)
        .map(|i| {
            format!(
                "    (part: \"Wide\", field: \"f{i}\", rule: Step(ladder: {ladder}, neutral: \"\\\"mid\\\"\")),\n"
            )
        })
        .collect();
    ("stacking.scaffold".to_string(), format!("[\n{rules}]"))
}

/// A `stacking.scaffold` of an `Add` rule for each (part, field) pair `fields` gives.
fn rules_file(fields: impl Iterator<Item = (String, String)>) -> (String, String) {
    let rules: String = fields
        .map(|(part, field)| format!("    (part: \"{part}\", field: \"{field}\", rule: Add(cap: 400)),\n"))
        .collect();
    ("stacking.scaffold".to_string(), format!("[\n{rules}]"))
}

impl Reach {
    /// The family of the axis it scales.
    fn axis(self) -> Axis {
        match self {
            Reach::FilledFromAMixinsMixin
            | Reach::GapsFromAnOverwrittenLineOverDrops
            | Reach::PartsOverPendingOverwrites => Axis::Parts,
            Reach::RulesOverParts
            | Reach::StackedOverAnOverwrittenLine
            | Reach::RuledFieldsAppended
            | Reach::RulesNamingNoFieldTouched
            | Reach::StepQuotedRungsHeld
            | Reach::StepQuotedRungsPending
            | Reach::Ladder => Axis::Rules,
            Reach::Chain
            | Reach::Diamond
            | Reach::PendingDiamond
            | Reach::PendingThroughAChain
            | Reach::Fanout
            | Reach::Takers
            | Reach::TakersMixinFromTop
            | Reach::TakersFromParent
            | Reach::TakersTopThenSmall
            | Reach::TakersSmallThenTop
            | Reach::TakersTwoNests
            | Reach::TakersEightNests
            | Reach::TakersSmallThenMixinFromTop
            | Reach::TakersDeepSetThenMixinsOverItsLeaves => Axis::Nest,
            Reach::OverWide => Axis::Entries,
            Reach::DupName => Axis::Fields,
        }
    }

    /// Its letter and what it is, for its name.
    fn slug(self) -> &'static str {
        match self {
            Reach::FilledFromAMixinsMixin => "item3a.filled_from_a_mixins_mixin",
            Reach::RulesOverParts => "item3b.rules_over_parts",
            Reach::StackedOverAnOverwrittenLine => "item3c.stacked_over_an_overwritten_line",
            Reach::RuledFieldsAppended => "item3d.ruled_fields_appended",
            Reach::GapsFromAnOverwrittenLineOverDrops => "item3e.gaps_from_an_overwritten_line_over_drops",
            Reach::PartsOverPendingOverwrites => "item3f.parts_over_pending_overwrites",
            Reach::RulesNamingNoFieldTouched => "item3g.rules_naming_no_field_touched",
            Reach::StepQuotedRungsHeld => "item3h.step_quoted_rungs_held",
            Reach::StepQuotedRungsPending => "item3i.step_quoted_rungs_pending",
            Reach::Chain => "chain.sixty_four_mixins_taken_by_entries",
            Reach::Diamond => "diamond.eight_levels_of_two_taken_by_entries",
            Reach::PendingDiamond => "diamond.pending_overwrites_eight_levels_of_two_taken_by_entries",
            Reach::PendingThroughAChain => "pending.overwrites_through_a_chain_of_eight",
            Reach::Fanout => "fanout.pending_overwrites_by_mixins_of_mixins_over_sixty_four_leaves",
            Reach::Ladder => "ladder.rungs_by_entries",
            Reach::OverWide => "origins.over_a_wide_overwritten_line",
            Reach::DupName => "dup_name.one_field_name_n_times",
            Reach::Takers => "takers.over_a_nest_of_a_hundred_leaves",
            Reach::TakersMixinFromTop => "takers.of_a_mixin_from_the_top_of_a_wide_nest",
            Reach::TakersFromParent => "takers.with_a_parent_that_took_a_small_mixin_over_a_wide_nest",
            Reach::TakersTopThenSmall => "takers.of_the_top_of_a_wide_nest_then_a_small_mixin",
            Reach::TakersSmallThenTop => "takers.of_a_small_mixin_then_the_top_of_a_wide_nest",
            Reach::TakersTwoNests => "takers.of_two_wide_nests_that_share_nothing",
            Reach::TakersEightNests => "takers.of_eight_wide_nests",
            Reach::TakersSmallThenMixinFromTop => {
                "takers.of_a_small_mixin_then_a_mixin_from_the_top_of_a_wide_nest"
            }
            Reach::TakersDeepSetThenMixinsOverItsLeaves => {
                "takers.of_a_deep_set_then_sixty_three_mixins_over_its_leaves"
            }
        }
    }

    /// Its files at `n`.
    fn files(self, n: usize) -> Vec<(String, String)> {
        let entry = |id: &str, is_abstract: bool, from: Option<&'static str>, with: &[&'static str]| Entry {
            id: id.to_string(),
            is_abstract,
            from: from.map(str::to_string),
            with: with.iter().map(|m| (*m).to_string()).collect(),
            fields: Vec::new(),
        };
        let with_field = |mut e: Entry, key: List, items: String| {
            e.fields.push((key, items));
            e
        };
        let wide = |name: &str, value: u32| format!("Wide({})", named_body(name, n, value));
        let field_rules = |name: &'static str, part: &'static str| {
            (0..n).map(move |i| (part.to_string(), format!("{name}{i}")))
        };
        let (entries, rules) = match self {
            Reach::FilledFromAMixinsMixin => (
                vec![
                    with_field(entry("p", true, None, &[]), List::Parts, parts_of("P", n, 1)),
                    entry("q", true, Some("p"), &[]),
                    entry("m", true, None, &["q"]),
                    entry("b", false, None, &["m"]),
                ],
                None,
            ),
            Reach::RulesOverParts => (
                vec![
                    with_field(entry("a", false, None, &[]), List::Parts, parts_of("P", n, 0)),
                    with_field(entry("m", true, None, &[]), List::Parts, parts_of("P", n, 1)),
                    entry("b", false, Some("a"), &["m"]),
                ],
                Some(rules_file((0..n).map(|i| (format!("P{i}"), "x".to_string())))),
            ),
            Reach::StackedOverAnOverwrittenLine => (
                vec![
                    with_field(entry("a", false, None, &[]), List::Parts, wide("f", 0)),
                    with_field(entry("w", true, Some("a"), &[]), List::Overwrites, wide("f", 5)),
                    with_field(entry("m", true, None, &[]), List::Overwrites, wide("f", 1)),
                    entry("b", false, Some("w"), &["m"]),
                ],
                Some(rules_file(field_rules("f", "Wide"))),
            ),
            Reach::RuledFieldsAppended => (
                vec![
                    with_field(entry("m1", true, None, &[]), List::Parts, wide("f", 1)),
                    with_field(entry("m2", true, None, &[]), List::Parts, wide("g", 2)),
                    entry("b", false, None, &["m1", "m2"]),
                ],
                Some(rules_file(field_rules("f", "Wide").chain(field_rules("g", "Wide")))),
            ),
            Reach::GapsFromAnOverwrittenLineOverDrops => (
                vec![
                    with_field(entry("a", false, None, &[]), List::Parts, parts_of("P", n, 0)),
                    with_field(entry("p", true, Some("a"), &[]), List::Overwrites, parts_of("P", n, 1)),
                    entry("m", true, Some("p"), &[]),
                    with_field(entry("d", false, Some("a"), &[]), List::Drop, drops_of(n)),
                    entry("b", false, Some("d"), &["m"]),
                ],
                None,
            ),
            Reach::PartsOverPendingOverwrites => (
                vec![
                    with_field(entry("a", false, None, &[]), List::Parts, parts_of("Q", n, 0)),
                    with_field(entry("o", true, None, &[]), List::Overwrites, parts_of("Q", n, PENDING)),
                    with_field(entry("m", true, None, &[]), List::Parts, parts_of("P", n, 1)),
                    entry("c", true, None, &["o", "m"]),
                    entry("b", false, Some("a"), &["c"]),
                ],
                None,
            ),
            Reach::RulesNamingNoFieldTouched => (
                vec![
                    with_field(entry("m", true, None, &[]), List::Parts, wide("f", 1)),
                    entry("b", false, None, &["m"]),
                ],
                Some(rules_file(field_rules("f", "Other"))),
            ),
            Reach::StepQuotedRungsHeld | Reach::StepQuotedRungsPending => {
                // `b`, from `a`, takes `m`, or takes `c`, which takes `m` and holds the stack (shape (i)).
                let mut entries = vec![
                    with_field(
                        entry("a", false, None, &[]),
                        List::Parts,
                        format!("Wide({})", quoted_body(n, "lo")),
                    ),
                    with_field(
                        entry("m", true, None, &[]),
                        List::Overwrites,
                        format!("Wide({})", quoted_body(n, "hi")),
                    ),
                ];
                if self == Reach::StepQuotedRungsPending {
                    entries.push(entry("c", true, None, &["m"]));
                    entries.push(entry("b", false, Some("a"), &["c"]));
                } else {
                    entries.push(entry("b", false, Some("a"), &["m"]));
                }
                (entries, Some(quoted_step_rules(n)))
            }
            Reach::Chain => (chain_entries(NEST_CHAIN, n, true), None),
            Reach::Diamond => (diamond_entries(NEST_LEVELS, n), None),
            Reach::PendingDiamond => (pending_diamond_entries(NEST_LEVELS, n), None),
            Reach::PendingThroughAChain => (pending_chain_entries(n), None),
            Reach::Fanout => (fanout_entries(n, n.min(FANOUT_LEAVES), FANOUT_GROUP, FANOUT_GROUP), None),
            Reach::Ladder => {
                let top = format!("r{}", n - 1);
                let taker = entry("b", false, Some("a"), &["m"]);
                let mut entries = vec![
                    with_field(entry("a", true, None, &[]), List::Parts, format!("Wide(f0: {top})")),
                    with_field(entry("m", true, None, &[]), List::Overwrites, format!("Wide(f0: {top})")),
                ];
                entries.extend(takers(n, &taker));
                let rungs: Vec<String> = (0..n).map(|i| format!("\"r{i}\"")).collect();
                let rule = format!(
                    "    (part: \"Wide\", field: \"f0\", rule: Step(ladder: [{}], neutral: \"{top}\")),\n",
                    rungs.join(", ")
                );
                (entries, Some(("stacking.scaffold".to_string(), format!("[\n{rule}]"))))
            }
            Reach::OverWide => {
                let taker = entry("b", false, Some("a"), &["m"]);
                let mut entries = vec![
                    with_field(entry("a", true, None, &[]), List::Parts, wide("f", 0)),
                    with_field(entry("p", true, Some("a"), &[]), List::Overwrites, wide("f", 1)),
                    entry("m", true, Some("p"), &[]),
                ];
                entries.extend(takers(n, &taker));
                (entries, None)
            }
            Reach::Takers => (takers_over_nest_entries(n, Takers::Top), None),
            Reach::TakersMixinFromTop => (takers_over_nest_entries(n, Takers::MixinFromTop), None),
            Reach::TakersFromParent => (takers_over_nest_entries(n, Takers::FromParent), None),
            Reach::TakersTopThenSmall => (takers_over_nest_entries(n, Takers::TopThenSmall), None),
            Reach::TakersSmallThenTop => (takers_over_nest_entries(n, Takers::SmallThenTop), None),
            Reach::TakersTwoNests => (takers_over_nest_entries(n, Takers::TwoNests), None),
            Reach::TakersEightNests => (takers_over_nest_entries(n, Takers::EightNests), None),
            Reach::TakersSmallThenMixinFromTop => {
                (takers_over_nest_entries(n, Takers::SmallThenMixinFromTop), None)
            }
            Reach::TakersDeepSetThenMixinsOverItsLeaves => {
                (deep_set_entries((n / DEEP_SET_SCALE).max(1)), None)
            }
            Reach::DupName => {
                let same = |value: u32| format!("Wide({})", vec![format!("f0: {value}"); n].join(", "));
                (
                    vec![
                        with_field(entry("a", true, None, &[]), List::Parts, same(0)),
                        with_field(entry("m1", true, None, &[]), List::Parts, same(1)),
                        entry("b", false, Some("a"), &["m1"]),
                    ],
                    None,
                )
            }
        };
        let mut text = String::from("[\n");
        for e in &entries {
            e.write(&mut text);
        }
        text.push(']');
        let mut files = vec![("shape.scaffold".to_string(), text)];
        files.extend(rules);
        files
    }

    /// What `b` reads to at `n`: its parts; its clashes, none but `DupName`'s (`m1` with itself) and the pending
    /// diamond's (its top two mixins on each field of the levels under them), every other reach having each field one
    /// mixin's; and the value its last part's last field holds, the last writer's, or under a rule `Add` the
    /// inherited value (`0`, or `w`'s `5`) and the one mixin's.
    fn expect(self, n: usize) -> Expect {
        let at = n - 1;
        let (parts, last) = match self {
            Reach::FilledFromAMixinsMixin
            | Reach::RulesOverParts
            | Reach::GapsFromAnOverwrittenLineOverDrops => (n, format!("P{at}(x: 1)")),
            Reach::StackedOverAnOverwrittenLine => (1, format!("f{at}: 6)")),
            // `m2`'s `g{i}` first, each stacked to its `2`, then each `f{i}` appended in the groups' order.
            Reach::RuledFieldsAppended => (1, format!("f{at}: 1)")),
            Reach::PartsOverPendingOverwrites => (2 * n, format!("P{at}(x: 1)")),
            Reach::RulesNamingNoFieldTouched => (1, format!("f{at}: 1)")),
            // `"lo"` the line holds, one rung up from it (`"hi"` over the neutral `"mid"`), is `"mid"`.
            Reach::StepQuotedRungsHeld => (1, format!("f{at}: \"mid\")")),
            Reach::StepQuotedRungsPending => (1, format!("f{at}: \"mid\")")),
            Reach::Chain => (2, "K(x: 1)".to_string()),
            Reach::Diamond => (1, "K(x: 1)".to_string()),
            Reach::PendingDiamond => (1, format!("f{}b: 1)", NEST_LEVELS - 1)),
            Reach::PendingThroughAChain | Reach::Fanout => (1, format!("f{at}: 1)")),
            Reach::Ladder => (1, format!("f0: r{at})")),
            Reach::OverWide => (1, format!("f{at}: 0)")),
            Reach::DupName => (1, "f0: 1)".to_string()),
            Reach::Takers
            | Reach::TakersMixinFromTop
            | Reach::TakersFromParent
            | Reach::TakersTopThenSmall
            | Reach::TakersSmallThenTop
            | Reach::TakersTwoNests
            | Reach::TakersEightNests
            | Reach::TakersSmallThenMixinFromTop
            | Reach::TakersDeepSetThenMixinsOverItsLeaves => (1, "K(x: 1)".to_string()),
        };
        // A name written twice in `m1`'s part reads as one clash of `m1` with itself on `f0`; the pending diamond's
        // top two mixins clash on each field of the levels under them, two fields a level; no other reach clashes.
        let clashes = match self {
            Reach::DupName => 1,
            Reach::PendingDiamond => 2 * (NEST_LEVELS - 1),
            _ => 0,
        };
        Expect { parts, clashes, verbs: 0, last }
    }
}

/// The depth of the `nest` chain, of the diamond in levels of two, and of the chain pending overwrites go through: held
/// fixed, never scaled past the caps of 64.
const NEST_CHAIN: usize = 64;
const NEST_LEVELS: usize = 8;
const NEST_PENDING: usize = 8;

/// How many mixins a mixin of the `Takers` family's nest takes: the cap on a taker's mixins, `Limits::mixins`.
const NEST_GROUP: usize = 64;

/// The leaves of the `Takers` family's nests, held so that a taker's line, a nest's leaves and the mixins over them
/// with a small mixin or several nests' tops beside, stays under the cap on the distinct mixins a line takes,
/// `Limits::line_mixins`. The width of a nest is held; `n` scales the takers.
const NEST_LEAVES: usize = 100;

/// The fan-out's leaf mixins, at most (`n` scales the overwrites each holds), held under `Limits::line_mixins` with the
/// mixins over them (`FANOUT_GROUP` each) that `b` takes.
const FANOUT_LEAVES: usize = 64;

/// How many mixins each mixin over the fan-out's leaves takes, and how many `b` takes: `fanout_entries`' `group` and
/// its `top`.
const FANOUT_GROUP: usize = 4;

/// `n` entries, each a copy of `taker`, the last `b` and the others `e0` to `e{n-2}`.
fn takers(n: usize, taker: &Entry) -> Vec<Entry> {
    (0..n)
        .map(|i| {
            let mut e = taker.clone();
            e.id = if i + 1 == n { "b".to_string() } else { format!("e{i}") };
            e
        })
        .collect()
}

/// A chain of `len` abstract mixins `m0` to `m{len-1}`, each taking the one before, taken by `takers_n` entries each
/// writing `K(x: 1)`; with `base`, `m0` holds the part `Base(x: 0)`.
fn chain_entries(len: usize, takers_n: usize, base: bool) -> Vec<Entry> {
    let mut entries: Vec<Entry> = (0..len)
        .map(|i| {
            let mut m = Entry::new(&format!("m{i}"), true);
            if i > 0 {
                m.with.push(format!("m{}", i - 1));
            } else if base {
                m.fields.push((List::Parts, "Base(x: 0)".to_string()));
            }
            m
        })
        .collect();
    let mut taker = Entry::new("b", false);
    taker.with.push(format!("m{}", len - 1));
    taker.fields.push((List::Parts, "K(x: 1)".to_string()));
    entries.extend(takers(takers_n, &taker));
    entries
}

/// `levels` levels of two abstract mixins `l{i}a` and `l{i}b`, each taking both of the level before, and what each
/// holds as `holds` gives it from its level and side (the lists of its entry): the one diamond that every shape, limit
/// test and dump builds from.
fn diamond_mixins(levels: usize, holds: impl Fn(usize, &str) -> Vec<(List, String)>) -> Vec<Entry> {
    let mut entries = Vec::new();
    for i in 0..levels {
        for side in ["a", "b"] {
            let mut m = Entry::new(&format!("l{i}{side}"), true);
            if i > 0 {
                m.with = vec![format!("l{}a", i - 1), format!("l{}b", i - 1)];
            }
            m.fields = holds(i, side);
            entries.push(m);
        }
    }
    entries
}

/// The top two mixins of a diamond of `levels` levels, which its takers take.
fn diamond_top(levels: usize) -> Vec<String> {
    vec![format!("l{}a", levels - 1), format!("l{}b", levels - 1)]
}

/// `diamond_mixins` holding no part, taken by `takers_n` entries each writing `K(x: 1)`. No mixin holds a part: a part
/// under a diamond is reached by two paths, which the read notes as a clash of the two mixins below the taker on each
/// field (two clashes in the earlier version, seen at 2 levels).
fn diamond_entries(levels: usize, takers_n: usize) -> Vec<Entry> {
    let mut entries = diamond_mixins(levels, |_, _| Vec::new());
    let mut taker = Entry::new("b", false);
    taker.with = diamond_top(levels);
    taker.fields.push((List::Parts, "K(x: 1)".to_string()));
    entries.extend(takers(takers_n, &taker));
    entries
}

/// `diamond_entries` of `levels` levels and one taker `b`, as the text of one file with each entry's line begun by
/// `indent`.
pub fn diamond(levels: usize, indent: &str) -> String {
    file_of(&diamond_entries(levels, 1), indent)
}

/// `diamond_mixins` each overwriting a field of the part `P` of its own (`f{i}a` or `f{i}b`) to `1`, which no mixin
/// holds: the overwrites are held pending, each mixin's list holding those of the levels under it; `a` holds
/// `P(z: 0)`, and `takers_n` entries from `a`, the last `b`, take the top two, so each lays the patches of both on the
/// part. `b`'s `P` is the fields of every level in the order of the levels, and a clash of the top two mixins on each
/// field of a level under the top.
fn pending_diamond_entries(levels: usize, takers_n: usize) -> Vec<Entry> {
    let mut a = Entry::new("a", true);
    a.fields.push((List::Parts, "P(z: 0)".to_string()));
    let mut entries = vec![a];
    entries.extend(diamond_mixins(levels, |i, side| vec![(List::Overwrites, format!("P(f{i}{side}: 1)"))]));
    let mut taker = Entry::new("b", false);
    taker.from = Some("a".to_string());
    taker.with = diamond_top(levels);
    entries.extend(takers(takers_n, &taker));
    entries
}

/// `pending_diamond_entries` of `levels` levels and one taker `b`, as the text of one file.
pub fn pending_diamond(levels: usize) -> String {
    file_of(&pending_diamond_entries(levels, 1), "    ")
}

/// A diamond of `levels` levels, each mixin holding a part of its own (`A{i}` or `B{i}`) and the part `S` both of a
/// level write, so the two clash on `S`'s fields: `a` takes the top two; `b`, from `a`, takes `l0a` and the top two
/// again (each laid on by `a`'s line and not again by `b`), and `c` takes the top two the other way round. As the
/// text of one file.
pub fn diamond_with_parts(levels: usize) -> String {
    let parts = |level: usize, side: &str| {
        let (part, w) = if side == "a" { ("A", 0) } else { ("B", 1) };
        vec![(List::Parts, format!("{part}{level}(x: {level}), S(v: {level}, w: {w})"))]
    };
    let mut entries = diamond_mixins(levels, parts);
    let top = diamond_top(levels);
    let mut a = Entry::new("a", false);
    a.with = top.clone();
    let mut b = Entry::new("b", false);
    b.from = Some("a".to_string());
    b.with = vec!["l0a".to_string(), top[1].clone(), top[0].clone()];
    b.fields.push((List::Parts, "K(x: 1)".to_string()));
    let mut c = Entry::new("c", false);
    c.with = vec![top[1].clone(), top[0].clone()];
    entries.extend([a, b, c]);
    file_of(&entries, "    ")
}

/// `a`, holding `Wide` of `n` fields at `0`; a chain of `min(n, 8)` abstract mixins, the one `j` overwriting each field
/// whose number is `j` modulo the chain's length to `1`; and `b`, from `a`, taking the last.
fn pending_chain_entries(n: usize) -> Vec<Entry> {
    let depth = NEST_PENDING.min(n);
    let mut a = Entry::new("a", false);
    a.fields.push((List::Parts, format!("Wide({})", named_body("f", n, 0))));
    let mut entries = vec![a];
    for j in 0..depth {
        let mut m = Entry::new(&format!("m{j}"), true);
        if j > 0 {
            m.with.push(format!("m{}", j - 1));
        }
        let body: Vec<String> = (j..n).step_by(depth).map(|i| format!("f{i}: 1")).collect();
        m.fields.push((List::Overwrites, format!("Wide({})", body.join(", "))));
        entries.push(m);
    }
    let mut b = Entry::new("b", false);
    b.from = Some("a".to_string());
    b.with.push(format!("m{}", depth - 1));
    entries.push(b);
    entries
}

/// `a`, holding `Wide` of `n` fields at `0`; `leaves` abstract mixins `s{j}` each overwriting the fields `f{i}` whose
/// number is `j` modulo `leaves` to `1` (one field each where `leaves` is `n`); mixins taking
/// `group` of them at a time (`m{g}`), and again `group` of those at a time (`t{level}_{g}`) for as long as more than
/// `top` are left; and `b`, from `a`, taking what is left.
fn fanout_entries(n: usize, leaves: usize, group: usize, top: usize) -> Vec<Entry> {
    let mut a = Entry::new("a", false);
    a.fields.push((List::Parts, format!("Wide({})", named_body("f", n, 0))));
    let mut entries = vec![a];
    let mut level: Vec<String> = (0..leaves).map(|j| format!("s{j}")).collect();
    for (j, name) in level.iter().enumerate() {
        let mut s = Entry::new(name, true);
        let body: Vec<String> = (j..n).step_by(leaves).map(|i| format!("f{i}: 1")).collect();
        s.fields.push((List::Overwrites, format!("Wide({})", body.join(", "))));
        entries.push(s);
    }
    let mut depth = 0;
    while depth == 0 || level.len() > top {
        let prefix = if depth == 0 { "m".to_string() } else { format!("t{depth}_") };
        let mut next = Vec::new();
        for (g, group) in level.chunks(group).enumerate() {
            let mut m = Entry::new(&format!("{prefix}{g}"), true);
            m.with = group.to_vec();
            next.push(m.id.clone());
            entries.push(m);
        }
        level = next;
        depth += 1;
    }
    let mut b = Entry::new("b", false);
    b.from = Some("a".to_string());
    b.with = level;
    entries.push(b);
    entries
}

/// The parents, leaves and mixins of the deep set, each so many: a taker's line holds the leaves, `M` and the mixins,
/// held under `Limits::line_mixins`, and it takes `M` and the mixins, held under `Limits::mixins`.
const DEEP_SET: usize = 63;

/// How many times fewer takers the deep set's shape makes than `n` (`Reach::TakersDeepSetThenMixinsOverItsLeaves`): a
/// taker costs at most what `Taken`'s doc bounds, some 10 ms in a debug build, where another shape's costs a few
/// microseconds.
const DEEP_SET_SCALE: usize = 16;

/// The `Reach::TakersDeepSetThenMixinsOverItsLeaves` shape: leaves `x0` to `x{DEEP_SET-1}`; parents `p0` to
/// `p{DEEP_SET-1}`, `p{i}` from `p{i-1}` taking `x{i}`; `M` from the last parent, so its set is `DEEP_SET` layers deep;
/// mixins `q0` to `q{DEEP_SET-1}` each taking every leaf; and `n` entries, the last `b`, each taking `M`, then the
/// `q`s, and writing `K(x: 1)`.
fn deep_set_entries(n: usize) -> Vec<Entry> {
    let leaves: Vec<String> = (0..DEEP_SET).map(|i| format!("x{i}")).collect();
    let mut entries: Vec<Entry> = leaves.iter().map(|name| Entry::new(name, true)).collect();
    for (i, leaf) in leaves.iter().enumerate() {
        let mut p = Entry::new(&format!("p{i}"), true);
        p.from = i.checked_sub(1).map(|above| format!("p{above}"));
        p.with = vec![leaf.clone()];
        entries.push(p);
    }
    let mut top = Entry::new("M", true);
    top.from = Some(format!("p{}", DEEP_SET - 1));
    entries.push(top);
    let mixins: Vec<String> = (0..DEEP_SET).map(|j| format!("q{j}")).collect();
    for name in &mixins {
        let mut q = Entry::new(name, true);
        q.with = leaves.clone();
        entries.push(q);
    }
    let mut taker = Entry::new("b", false);
    taker.with = std::iter::once("M".to_string()).chain(mixins).collect();
    taker.fields.push((List::Parts, "K(x: 1)".to_string()));
    entries.extend(takers(n, &taker));
    entries
}

/// What each taker over a wide nest takes (the top, or a mixin `m` whose parent is the top, or the tops of several
/// nests), and what it has beside that or above itself (a small mixin `z`, a parent `a`).
#[derive(Clone, Copy)]
enum Takers {
    /// The top alone.
    Top,
    /// One mixin `m` whose parent is the top.
    MixinFromTop,
    /// The top, the taker's parent `a` having taken one small mixin `z`.
    FromParent,
    /// The top, then `z`.
    TopThenSmall,
    /// `z`, then the top.
    SmallThenTop,
    /// Two nests of half the leaves that share nothing, both tops.
    TwoNests,
    /// Eight nests of an eighth of the leaves each, all eight tops.
    EightNests,
    /// `z`, then one mixin `m` whose parent is the top.
    SmallThenMixinFromTop,
}

/// A nest of `leaves` abstract leaf mixins `{prefix}l0` to `{prefix}l{leaves-1}` with no part, taken `NEST_GROUP` at a
/// time by mixins `{prefix}u{depth}_{g}`, and again that many of those at a time while more than one is left; its
/// entries pushed to `entries`, and its top's name returned. The top's `taken` holds the leaves and the mixins over
/// them but itself.
fn nest_of(prefix: &str, leaves: usize, entries: &mut Vec<Entry>) -> String {
    let mut level: Vec<String> = (0..leaves).map(|i| format!("{prefix}l{i}")).collect();
    entries.extend(level.iter().map(|name| Entry::new(name, true)));
    let mut depth = 0;
    while depth == 0 || level.len() > 1 {
        let mut next = Vec::new();
        for (g, chunk) in level.chunks(NEST_GROUP).enumerate() {
            let mut m = Entry::new(&format!("{prefix}u{depth}_{g}"), true);
            m.with = chunk.to_vec();
            next.push(m.id.clone());
            entries.push(m);
        }
        level = next;
        depth += 1;
    }
    level.swap_remove(0)
}

/// The entries of a nest of `NEST_LEAVES` leaves (two of half, eight of an eighth, by `kind`), held under the cap on a
/// line's mixins (`Limits::line_mixins`); and `n` entries, the last `b`, each taking the top, or by `kind` a mixin `m`
/// whose parent is the top, with a small mixin `z` beside it or a parent `a` above the taker, or the tops of several
/// nests, and writing `K(x: 1)`. A top's `taken` holds the leaves of its nest, and each taker takes that set, or each
/// top's. `n` scales the takers alone.
fn takers_over_nest_entries(n: usize, kind: Takers) -> Vec<Entry> {
    let mut pieces = Pieces::default();
    let count = match kind {
        Takers::TwoNests => 2,
        Takers::EightNests => 8,
        _ => 1,
    };
    let tops = pieces.nests(count);
    let mut taker = Entry::new("b", false);
    match kind {
        Takers::Top | Takers::TwoNests | Takers::EightNests => taker.with = tops,
        Takers::MixinFromTop => taker.with = vec![pieces.mixin_from(&tops[0])],
        Takers::FromParent => {
            taker.with = tops;
            let mut a = Entry::new("a", true);
            a.with = vec![pieces.small()];
            pieces.entries.push(a);
            taker.from = Some("a".to_string());
        }
        Takers::TopThenSmall => {
            taker.with = tops;
            taker.with.push(pieces.small());
        }
        Takers::SmallThenTop => {
            taker.with = vec![pieces.small()];
            taker.with.extend(tops);
        }
        Takers::SmallThenMixinFromTop => {
            let z = pieces.small();
            taker.with = vec![z, pieces.mixin_from(&tops[0])];
        }
    }
    taker.fields.push((List::Parts, "K(x: 1)".to_string()));
    pieces.entries.extend(takers(n, &taker));
    pieces.entries
}

/// The entries a `Takers` shape is made of, as its nests, small mixin and mixin from a top push them.
#[derive(Default)]
struct Pieces {
    entries: Vec<Entry>,
}

impl Pieces {
    /// `count` nests of `NEST_LEAVES / count` leaves, the tops' names returned.
    fn nests(&mut self, count: usize) -> Vec<String> {
        let prefix = |k: usize| if count == 1 { String::new() } else { format!("s{k}_") };
        (0..count).map(|k| nest_of(&prefix(k), NEST_LEAVES / count, &mut self.entries)).collect()
    }

    /// The small mixin `z`, named.
    fn small(&mut self) -> String {
        self.entries.push(Entry::new("z", true));
        "z".to_string()
    }

    /// The mixin `m` whose parent is `top`, named.
    fn mixin_from(&mut self, top: &str) -> String {
        let mut m = Entry::new("m", true);
        m.from = Some(top.to_string());
        self.entries.push(m);
        "m".to_string()
    }
}

/// One entry of a shape's file, written in the order `id`, `abstract`, `from`, `with`, then its lists.
#[derive(Clone)]
struct Entry {
    id: String,
    is_abstract: bool,
    from: Option<String>,
    with: Vec<String>,
    fields: Vec<(List, String)>,
}

impl Entry {
    fn new(id: &str, is_abstract: bool) -> Self {
        Self { id: id.to_string(), is_abstract, from: None, with: Vec::new(), fields: Vec::new() }
    }

    fn write(&self, out: &mut String) {
        self.write_indented(out, "    ");
    }

    /// The entry's line begun by `indent`.
    fn write_indented(&self, out: &mut String, indent: &str) {
        let _ = write!(out, "{indent}(id: \"{}\"", self.id);
        if self.is_abstract {
            out.push_str(", abstract: true");
        }
        if let Some(from) = &self.from {
            let _ = write!(out, ", from: \"{from}\"");
        }
        if !self.with.is_empty() {
            let with: Vec<String> = self.with.iter().map(|m| format!("\"{m}\"")).collect();
            let _ = write!(out, ", with: [{}]", with.join(", "));
        }
        for (list, items) in &self.fields {
            let _ = write!(out, ", {}: [{items}]", list.key());
        }
        out.push_str("),\n");
    }
}

/// A file of `entries`, each line begun by `indent`.
fn file_of(entries: &[Entry], indent: &str) -> String {
    let mut text = String::from("[\n");
    for e in entries {
        e.write_indented(&mut text, indent);
    }
    text.push(']');
    text
}

/// What a read came to, as far as a shape's check needs: the first fault (a file's or an entry's), and what `b` reads
/// to (`Summary`).
#[derive(Debug)]
pub struct Got {
    pub fault: Option<String>,
    pub b: Option<Summary>,
}

/// What `b` read to: its part, clash and verb counts, and the end of its last part's text (`tail`, its last
/// `TAIL_BYTES` bytes as `tail_of` cuts them), where an `Expect`'s `last` is the end that text must have.
#[derive(Debug, PartialEq, Eq)]
pub struct Summary {
    pub parts: usize,
    pub clashes: usize,
    pub verbs: usize,
    pub tail: String,
}

/// How many bytes `tail_of` keeps of a part's text.
pub const TAIL_BYTES: usize = 64;

/// The last `TAIL_BYTES` bytes of `text` (all of it when shorter or not on a character's edge).
fn tail_of(text: &str) -> String {
    text.get(text.len().saturating_sub(TAIL_BYTES)..).unwrap_or(text).to_string()
}

/// The `Got` of a read's `faults` and `entries`, of `read_owned`'s types or `read`'s, `$cut` giving the end of a part's
/// text (`tail_of`): one body for the two, whose types differ.
macro_rules! got_of {
    ($faults:expr, $entries:expr, $cut:expr) => {{
        let fault = $faults.first().map(|f| format!("{f:?}")).or_else(|| {
            $entries.iter().find_map(|e| e.line.as_ref().err().map(|what| format!("{}: {what}", e.id)))
        });
        let b = $entries.iter().find(|e| e.id == "b").and_then(|e| e.line.as_ref().ok()).map(|b| Summary {
            parts: b.parts.len(),
            clashes: b.clashes.len(),
            verbs: b.uses.len(),
            tail: b.parts.last().map($cut).unwrap_or_default(),
        });
        Got { fault, b }
    }};
}

impl Got {
    pub fn of_read(read: &Read) -> Self {
        got_of!(read.faults, read.entries, |p: &scofflaw::KeptPart| tail_of(&p.text))
    }

    fn of_flats(flats: &scofflaw::Flats<'_>) -> Self {
        got_of!(flats.faults, flats.entries, |p: &scofflaw::PartText<'_>| tail_of(p.text.as_str()))
    }
}

/// A read's result, kept whole past the clock (`read_owned`) or summed up inside it (`read`, whose lines live only
/// for its closure).
pub enum Run {
    Owned(Read),
    Lent(Got),
}

impl Run {
    /// What the read came to: an owned read summed up as `read`'s closure sums it.
    pub fn got(self) -> Got {
        match self {
            Run::Owned(read) => Got::of_read(&read),
            Run::Lent(got) => got,
        }
    }
}

/// A shape's files as the reads take them.
pub fn borrowed(files: &[(String, String)]) -> Vec<(&str, &str)> {
    files.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect()
}

/// The file set `files` read once through `read` (`lent` true) or `read_owned` (false).
pub fn run(files: &[(&str, &str)], lent: bool) -> Run {
    run_by(&EveryPart, files, lent)
}

/// `run` by `schema`.
fn run_by(schema: &dyn Schema, files: &[(&str, &str)], lent: bool) -> Run {
    if lent {
        Run::Lent(read(schema, files, |flats| Got::of_flats(&flats)))
    } else {
        Run::Owned(read_owned(schema, files))
    }
}

impl Shape {
    /// Whether `got` is what this shape reads to at `n`: no fault, and `b`'s counts and last part's end.
    pub fn check(&self, n: usize, path: &str, got: &Got) -> Result<(), String> {
        self.expect(n).check(&format!("{} at {n} on {path}", self.name()), got)
    }
}

impl Expect {
    /// Whether `got` is this: no fault, and `b`'s counts and last part's end; `at` names the shape, size and path.
    pub fn check(&self, at: &str, got: &Got) -> Result<(), String> {
        let want = self;
        if let Some(fault) = &got.fault {
            return Err(format!("{at}: faulted: {fault}"));
        }
        let Some(b) = &got.b else {
            return Err(format!("{at}: b is not read"));
        };
        if (b.parts, b.clashes, b.verbs) != (want.parts, want.clashes, want.verbs) {
            return Err(format!(
                "{at}: b's parts, clashes and verbs are {:?}, not {:?}",
                (b.parts, b.clashes, b.verbs),
                (want.parts, want.clashes, want.verbs)
            ));
        }
        if !b.tail.ends_with(&want.last) {
            return Err(format!("{at}: b's last part ends {:?}, not {:?}", b.tail, want.last));
        }
        Ok(())
    }
}

/// The best of five times `shape` of `n` took through `read` (`lent`) or `read_owned`, each read's result checked after
/// its clock stops: a shape that faults or reads to anything else panics, naming the shape, the size and the path.
pub fn shape_time(shape: &Shape, n: usize, lent: bool) -> Duration {
    let files = shape.files(n);
    let files = borrowed(&files);
    let path = if lent { "read" } else { "read_owned" };
    best_of_five_checked(
        || run(&files, lent),
        |result| {
            if let Err(what) = shape.check(n, path, &result.got()) {
                panic!("{what}");
            }
        },
    )
}

/// One of three nesting inputs, at a size timed (`nest_review`): its name, files and
/// what `b` reads to.
pub struct Review {
    pub name: String,
    pub files: Vec<(String, String)>,
    pub expect: Expect,
}

/// The nesting inputs at their own sizes, none larger (a diamond doubles its work a level in the earlier version's
/// code, and 40 levels does not finish): the diamond (`x7_diamond`) at 18, 20, 22 and 24 levels, the chain of `n`
/// mixins (`x5_mixin_chain`) at 2,500 and 10,000, the fan-out (`x11_fanout`) at 1,024, 4,096 and 16,384, which `b`
/// takes as 16, 64 and 256 mixins each taking 64. Each input's cap at the defaults: the diamonds pass none (they nest
/// 18 to 24 deep and hold 36 to 48 distinct mixins); the chain nests `n` deep, past `Limits::mixin_depth`, and holds
/// `n` distinct mixins, past `Limits::line_mixins`; the fan-out has `b` take 1,040 and more distinct mixins, past
/// `Limits::line_mixins`, and the last one 256 mixins at once, past `Limits::mixins` too. All are read by `Roomy`.
pub fn review_inputs() -> Vec<Review> {
    let text = |entries: Vec<Entry>| {
        let mut text = String::from("[\n");
        for e in &entries {
            e.write(&mut text);
        }
        text.push(']');
        vec![("shape.scaffold".to_string(), text)]
    };
    let one_part = |last: &str| Expect { parts: 1, clashes: 0, verbs: 0, last: last.to_string() };
    let mut inputs = Vec::new();
    for levels in [18, 20, 22, 24] {
        inputs.push(Review {
            name: format!("diamond of {levels} levels of two"),
            files: text(diamond_entries(levels, 1)),
            expect: one_part("K(x: 1)"),
        });
    }
    for n in [2_500, 10_000] {
        inputs.push(Review {
            name: format!("chain of {n} mixins"),
            files: text(chain_entries(n, 1, false)),
            expect: one_part("K(x: 1)"),
        });
    }
    for n in [1_024, 4_096, 16_384] {
        inputs.push(Review {
            name: format!("fan-out of {n} pending overwrites"),
            files: text(fanout_entries(n, n, 64, usize::MAX)),
            expect: one_part(&format!("f{}: 1)", n - 1)),
        });
    }
    inputs
}

/// The best of five times `review` took through `read` (`lent`) or `read_owned`, by `Roomy`, each result checked after
/// its clock stops.
pub fn review_time(review: &Review, lent: bool) -> Duration {
    let files = borrowed(&review.files);
    let path = if lent { "read" } else { "read_owned" };
    best_of_five_checked(
        || run_by(&Roomy, &files, lent),
        |result| {
            if let Err(what) = review.expect.check(&format!("{} on {path}", review.name), &result.got()) {
                panic!("{what}");
            }
        },
    )
}

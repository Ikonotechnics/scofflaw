# Writing `.scaffold` files

This guide shows what each feature of a `.scaffold` file does, by example. Each example gives one or more files and
then what scofflaw reads them to. `docs/SPEC.md` is the exact grammar; this is the meaning.

How to read the results below: each line is an entry the read keeps, with its parts in order. Abstract entries are
left out, because they never stand for a thing of their own. Under an entry, `uses` lines are its verbs and `clash`
lines are fields that two of its mixins both gave. A `fault` line is a file or entry the read refused. Every example
here is checked against the library by `tests/format_guide.rs`, so what you see is what the code does.

## A file

A `.scaffold` file is a RON list of entries. An entry has an `id` and, usually, a list of `parts`. A part is any RON
value that starts with a name: `Terrain`, `Name("rampart")` and `Weight(grams: 9000)` are parts called `Terrain`,
`Name` and `Weight`. An entry holds at most one part of each name.

```ron
[
    (id: "boulder", parts: [Terrain, Name("boulder"), Weight(grams: 90000)]),
    (id: "pebble", parts: [Name("pebble")]),
]
```

```text
boulder: Terrain, Name("boulder"), Weight(grams: 90000)
pebble: Name("pebble")
```

scofflaw keeps each part as the text you wrote. It never decides what `Weight` means: your program decodes it into
its own type (`examples/basic.rs`).

An entry may have these fields, in any order:

| Field | Example | What it does |
| --- | --- | --- |
| `id` | `id: "wall"` | Names the entry. Required, and unique across every file of the read. |
| `parts` | `parts: [Terrain, Name("wall")]` | The entry's own parts. |
| `from` | `from: "wall"` | Starts from a parent's parts. |
| `abstract` | `abstract: true` | Makes the entry a parent or mixin only. |
| `with` | `with: ["glowing", "heavy"]` | Lays on mixins. |
| `drop` | `drop: ["Opaque"]` | Removes inherited parts by name. |
| `overwrites` | `overwrites: [Melee(sides: 8)]` | Changes single fields of an inherited part. |
| `uses` | `uses: [(verb: "drink", do: [Heal(2)])]` | Verbs, each with a list of effects. |

## `from`: start from a parent

An entry with `from` starts with every part of its parent, in the parent's order, and its own parts follow in the
order it writes them. A part of its own with the same name as an inherited one replaces it, so the new part sits with
the entry's own parts at the end. The parent can be in any file of the read, and can have a parent of its own.

```ron
[
    (id: "wall", parts: [Terrain, Opaque, Weight(grams: 5000)]),
    (id: "rampart", from: "wall", parts: [Name("rampart"), Weight(grams: 9000)]),
    (id: "old rampart", from: "rampart", parts: [Name("old rampart")]),
]
```

```text
wall: Terrain, Opaque, Weight(grams: 5000)
rampart: Terrain, Opaque, Name("rampart"), Weight(grams: 9000)
old rampart: Terrain, Opaque, Weight(grams: 9000), Name("old rampart")
```

## `abstract`: a parent that is not a thing

An abstract entry is never a thing of its own: it is only a parent or a mixin. A read still keeps it in
`Read::entries`, marked `is_abstract`, and `Read::concrete` leaves it out.

```ron
[
    (id: "blade", abstract: true, parts: [Melee(bonus: 0, sides: 6)]),
    (id: "knife", from: "blade", parts: [Name("knife")]),
]
```

```text
knife: Melee(bonus: 0, sides: 6), Name("knife")
```

## `with`: mixins

`with` names abstract entries whose parts are laid on, in the order listed, before the entry's own parts. A later
mixin's part replaces an earlier one's of the same name, and the entry's own parts replace both.

```ron
[
    (id: "glowing", abstract: true, parts: [Light(4)]),
    (id: "heavy", abstract: true, parts: [Weight(grams: 9000)]),
    (id: "lamp", with: ["glowing", "heavy"], parts: [Name("lamp")]),
    (id: "dim lamp", from: "lamp", parts: [Light(1), Name("dim lamp")]),
]
```

```text
lamp: Light(4), Weight(grams: 9000), Name("lamp")
dim lamp: Weight(grams: 9000), Light(1), Name("dim lamp")
```

Mixins can live in a file of their own:

```ron
[
    (id: "torch", with: ["glowing"], parts: [Name("torch")]),
]
```

```ron
[
    (id: "glowing", abstract: true, parts: [Light(4)]),
]
```

```text
torch: Light(4), Name("torch")
```

A mixin that an ancestor already took is not laid on again. When a mixin has a parent of its own, what it inherits
only fills parts the entry does not have yet; what the mixin gives itself replaces as usual. Here `lantern` keeps its
own parent's `Fuel(50)` rather than the `Fuel(10)` that `blazing` inherited, and takes the `Light(8)` that `blazing`
gives itself.

```ron
[
    (id: "lit", abstract: true, parts: [Light(1), Fuel(10)]),
    (id: "blazing", abstract: true, from: "lit", parts: [Light(8)]),
    (id: "lantern base", parts: [Fuel(50), Name("lantern")]),
    (id: "lantern", from: "lantern base", with: ["blazing"]),
]
```

```text
lantern base: Fuel(50), Name("lantern")
lantern: Fuel(50), Name("lantern"), Light(8)
```

## `drop`: remove an inherited part

`drop` removes parts by name from what the entry inherited, before its own parts are added.

```ron
[
    (id: "wall", parts: [Terrain, Opaque, BlocksMovement]),
    (id: "window", from: "wall", drop: ["Opaque"]),
]
```

```text
wall: Terrain, Opaque, BlocksMovement
window: Terrain, BlocksMovement
```

## `overwrites`: change one field

An overwrite names a part and some of its fields. It changes just those fields of the part the entry inherited, and
leaves the rest of the text alone.

```ron
[
    (id: "sword", parts: [Melee(bonus: 0, sides: 6), Name("sword")]),
    (id: "longsword", from: "sword", parts: [Name("longsword")], overwrites: [Melee(sides: 8)]),
]
```

```text
sword: Melee(bonus: 0, sides: 6), Name("sword")
longsword: Melee(bonus: 0, sides: 8), Name("longsword")
```

A mixin's overwrites patch the entry that takes the mixin, which is how a mixin like "sharp" adds to any weapon:

```ron
[
    (id: "sword", parts: [Melee(bonus: 0, sides: 6), Name("sword")]),
    (id: "sharp", abstract: true, overwrites: [Melee(bonus: 2)]),
    (id: "sharp sword", from: "sword", with: ["sharp"]),
]
```

```text
sword: Melee(bonus: 0, sides: 6), Name("sword")
sharp sword: Melee(bonus: 2, sides: 6), Name("sword")
```

Fields of a tuple part are named by their position, from `0`: `overwrites: [Light(0: 6)]` changes `Light(4)` to
`Light(6)`. An overwrite of a part the entry does not have is a mistake, and the entry is left out:

```ron
[
    (id: "rock", parts: [Name("rock")], overwrites: [Melee(bonus: 2)]),
]
```

```text
rock: left out: rock overwrites Melee, which nothing above it has
```

## `uses`: verbs and their effects

`uses` lists verbs, each with the effects it does. Effects are kept as text, like parts. A child's verb of the same
name replaces its parent's, and like a replaced part it moves to the end.

```ron
[
    (id: "potion", uses: [(verb: "drink", do: [Heal(2), Cure("rot")]), (verb: "throw", do: [Splash(1)])]),
    (id: "tonic", from: "potion", uses: [(verb: "drink", do: [Heal(5)])]),
]
```

```text
potion: (no parts)
  uses drink: Heal(2), Cure("rot")
  uses throw: Splash(1)
tonic: (no parts)
  uses throw: Splash(1)
  uses drink: Heal(5)
```

## Stacking: when two mixins give the same field

When two mixins of one entry both give a field, that is a clash. With no rule for the field, the later mixin's value
wins, and the read reports the clash so you can see it happened, even when both gave the same value.

```ron
[
    (id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "honed", abstract: true, parts: [Melee(bonus: 2, sides: 4)]),
    (id: "knife", with: ["keen", "honed"]),
]
```

```text
knife: Melee(bonus: 2, sides: 4)
  clash: knife Melee.bonus by keen, honed: 2
  clash: knife Melee.sides by keen, honed: 4
```

A file named `stacking.scaffold` gives rules that combine such values instead. `Add(cap: N)` adds every mixin's
whole number to the inherited one (0 if nothing was inherited), never past `cap`; `(held)` marks a value the cap cut.
A stacking rule applies only to parts your `Parts` schema names (`parts.add::<Melee>("Melee")` or
`parts.add_unchecked("Melee")`).

```ron
[
    (id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "honed", abstract: true, parts: [Melee(bonus: 2, sides: 4)]),
    (id: "whetted", abstract: true, parts: [Melee(bonus: 2, sides: 4)]),
    (id: "knife", with: ["keen", "honed"]),
    (id: "razor", with: ["keen", "honed", "whetted"]),
]
```

```ron
// stacking.scaffold
[(part: "Melee", field: "bonus", rule: Add(cap: 6))]
```

```text
knife: Melee(bonus: 5, sides: 4)
  clash: knife Melee.bonus by keen, honed: 5
  clash: knife Melee.sides by keen, honed: 4
razor: Melee(bonus: 6, sides: 4)
  clash: razor Melee.bonus by keen, honed, whetted: 6 (held)
  clash: razor Melee.sides by keen, honed, whetted: 4
```

`Step(ladder: [...], neutral: "...")` treats the field as a rung on a ladder of words. Each mixin moves the inherited
rung (the neutral one if nothing was inherited) by its own distance from neutral, and the result stops at the ladder's
ends.

```ron
[
    (id: "base", parts: [Size(mid)]),
    (id: "big", abstract: true, parts: [Size(large)]),
    (id: "shrunk", abstract: true, parts: [Size(small)]),
    (id: "giant", from: "base", with: ["big", "big too"]),
    (id: "big too", abstract: true, parts: [Size(large)]),
    (id: "even", from: "base", with: ["big", "shrunk"]),
]
```

```ron
// stacking.scaffold
[(part: "Size", field: "0", rule: Step(ladder: ["tiny", "small", "mid", "large", "vast"], neutral: "mid"))]
```

```text
base: Size(mid)
giant: Size(vast)
  clash: giant Size.0 by big, big too: vast
even: Size(mid)
  clash: even Size.0 by big, shrunk: mid
```

The entry's own parts and overwrites still come after stacking, and the clash says what they made of the field:

```ron
[
    (id: "keen", abstract: true, parts: [Melee(bonus: 3, sides: 4)]),
    (id: "honed", abstract: true, parts: [Melee(bonus: 2, sides: 4)]),
    (id: "blunted knife", with: ["keen", "honed"], overwrites: [Melee(bonus: 1)]),
]
```

```ron
// stacking.scaffold
[(part: "Melee", field: "bonus", rule: Add(cap: 6))]
```

```text
blunted knife: Melee(bonus: 1, sides: 4)
  clash: blunted knife Melee.bonus by keen, honed: 5, then 1 by blunted knife
  clash: blunted knife Melee.sides by keen, honed: 4
```

## The order inside one entry

For each entry, scofflaw starts at its eldest ancestor and works down to the entry itself. At each step it lays on that
step's mixins in `with` order, then applies its `drop`, then its own `parts`, then its `uses`, then its `overwrites`.

## Mistakes

A file that cannot be read at all is a fault on the whole file, and none of its entries are kept. An entry that is
wrong is left out with the reason, and everything else still reads. Neither stops the read.

```ron
[
    (id: "ghost", from: "nobody"),
    (id: "rock", parts: [Terrain]),
]
```

```ron
[ (id: "broken", parts: [Name("x")]
```

```text
fault: b.scaffold: the whole file: line 2, column 1: the text ended inside a value
ghost: left out: no parent nobody
rock: Terrain
```

A misspelt name is a mistake too, where the program reading your files has told scofflaw what a part holds. If it has
told it that `Melee` has the fields `bonus` and `sides`, then `overwrites: [Melee(side: 8)]` and
`parts: [Melee(bonus: 1, sids: 4)]` leave their entry out with the reason, such as
`sword overwrites Melee's side, but the part Melee has no field side (did you mean sides?)`. Without that, such an
overwrite would quietly do nothing. If the program reads strictly, a part name it does not know, such as `Meele`, is
a mistake in the same way; otherwise it is a part of its own name that nothing reads.

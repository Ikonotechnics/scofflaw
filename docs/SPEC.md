# The value syntax of `.scaffold` files

This document is the grammar scofflaw's own decoder reads, from bytes up. Values are a strict subset of RON (Rusty Object
Notation, version 0.10.1, the `ron` crate) for now. The decoder refuses each form RON reads and the subset does not, and
it refuses it by name (a "departure", listed in full in the section "Departures"). The README's section on values points
here.

Every production below heads a line as `[P-name]`, then its rule, then one sentence. The ids are unique, lowercase and
hyphenated. A conformance case cites the ids it exercises, and a gate check reads red on a production no case cites.

## Notation

The rules are plain EBNF. `=` defines, `|` chooses, `[ x ]` is optional, `{ x }` is any number of repeats (zero or
more), `( x )` groups, `"x"` is the literal text x, `"a" to "z"` is a range of single characters, `- x` after a set
removes x from it, and `? text ?` is a plain-words condition the rule cannot spell. Whitespace in a rule is only
spacing. The name `skip` (defined below) stands wherever the syntax allows whitespace and comments.

A rule says what text is well formed. Which of the forms a given value takes is chosen by the Rust type that reads it
(the "typed" read), or by the text alone when the reader asks for any value (the "untyped" read, used for the `Value`
tree and for skipping). The section "Reading rules the grammar does not carry" lists what the type decides.

## Bytes and UTF-8

[P-text] `text = { ? any Unicode scalar value ? }`
A text is a sequence of Unicode scalar values, so every position counts characters and never bytes.

The decoder reads a Rust `&str`: a file or a part that is not valid UTF-8 is refused by whoever turns bytes into the
`&str`, before the decoder runs, and the decoder has no rule for it. A byte order mark (U+FEFF) is an ordinary character
that no production accepts outside a string, a char or a comment, so a file that starts with one is refused. A NUL or
any other control character is an ordinary character inside a string, a char or a comment, and refused elsewhere.

## Whitespace and comments

[P-ws-char] `ws-char = " " | "\t" | "\n" | "\r"`
Whitespace is a space, a tab, a line feed or a carriage return, and nothing else. The other characters RON reads as
whitespace are the departure `OddSpace` (decision S4).

[P-line-comment] `line-comment = "//" { ? any char except "\n" ? }`
A line comment runs from `//` to the next line feed or the end of the text, and the line feed itself is whitespace.

[P-block-comment] `block-comment = "/*" { block-comment | block-char } "*/"` where `block-char` is `? any char that does not begin "/*" or "*/" ?`
A block comment nests as RON's do: each inner `/*` opens a level and each `*/` closes one, and a lone `/` or `*` is an
ordinary character inside a comment.

[P-skip] `skip = { ws-char | line-comment | block-comment }`
Whitespace and comments may stand between any two tokens, except where a rule below says no gap is allowed.

A `/` outside a string or char that does not begin `//` or `/*` is refused, and so is a block comment that is never closed.
An unclosed line comment at the end of a text is not a fault.

## Identifiers

[P-ident] `ident = ident-start { ident-start | digit }` with `ident-start = "A" to "Z" | "a" to "z" | "_"`
An identifier is an ASCII letter or underscore followed by ASCII letters, digits and underscores. A raw identifier
(`r#type`, and `r#` before any character RON 0.10.1 takes in a raw name: `.`, `+`, `-` or a non-ASCII one) is the
departure `RawIdent` (decision S1). A non-ASCII character where a token begins, or right after an identifier, is
`NonAsciiIdent` (decision S2), unless it is an odd space (`OddSpace`) or one Unicode keeps out of identifiers by its
class (whitespace, a control, the byte order mark U+FEFF), which is `Unexpected`. Without XID tables every other such
character counts, letter or not: RON either reads it into an identifier (a combining mark such as U+0306 after `o`
continues one, `℘` begins one) or refuses the text, so the departure never refuses a text RON reads otherwise.
The scanners that read a part's or a field's name without decoding (`flatten::name_of`, `fields::Scan::ident`) take no
Unicode numeral (`is_numeric`) as a name's first character (`lex::name_start`), which differs from RON 0.10.1's `_` or
`XID_Start` first (`parse.rs` 24-25) at one edge: a letter numeral (`Nl`, such as U+216B) is `XID_Start`, so RON takes
it first where scofflaw does not.

An identifier ends at the first character that is not part of it, so `truex` is one identifier and not `true` and `x`.
A word that is one of the literals `true`, `false`, `None` or `Some` is read as that literal wherever the grammar expects
a value, and as an ordinary identifier where it expects a name or a field.

## Literals

[P-digit-run] `digit-run = digit { digit }` with `digit = "0" to "9"`
A run of decimal digits of any length.

[P-int-part] `int-part = "0" | nonzero-digit { digit }` with `nonzero-digit = "1" to "9"`
The whole-number part of a decimal integer or a float has no leading zero: `0`, `0.5` and `10` read, and `007` and
`00.5` are the departure `LeadingZero` (decision S6).

[P-hex-run] `hex-run = hex-digit { hex-digit }` with `hex-digit = digit | "a" to "f" | "A" to "F"`
A run of hexadecimal digits in either case.

[P-sign] `sign = "+" | "-"`
A sign is a plain `+` or `-`, written directly before the digits with nothing between (`- 1` is refused).

[P-int-dec] `int-dec = [ sign ] int-part`
A decimal integer, signed or not.

[P-int-hex] `int-hex = [ sign ] "0x" hex-run`
A hexadecimal integer with a lowercase `0x` prefix, signed or not (`0X1` is refused).

[P-exponent] `exponent = ( "e" | "E" ) [ sign ] digit-run`
An exponent is `e` or `E`, an optional sign and decimal digits.

[P-float] `float = [ sign ] int-part [ "." digit-run ] [ exponent ]`
A float has digits on both sides of any point and an optional exponent (`.5`, `5.`, `-.5` and `1.e3` are the departure
`BareDot`, decision S5), and a float whose value overflows the type reads
as infinity (`1e400`) and one that underflows reads as zero, as Rust's own parse does.

[P-bool] `bool = "true" | "false"`
A bool is the word `true` or `false`, ended by a character that cannot continue an identifier.

[P-string] `string = '"' { string-char | string-escape } '"'`
A string is double quotes around any characters and escapes, and may hold raw line feeds.

[P-string-char] `string-char = ? any char except '"' and "\" ?`
Any character except the quote and the backslash stands for itself inside a string.

[P-string-escape] `string-escape = "\" ( "n" | "r" | "t" | "0" | "\" | '"' | "'" | unicode-escape )`
A backslash starts an escape: line feed, carriage return, tab, NUL, backslash, double quote, single quote or a unicode escape. A `\x` escape is the departure `HexEscape` (decision S3).

[P-unicode-escape] `unicode-escape = "u{" hex-digit { hex-digit } "}"` where `? one to six hex digits whose value is a Unicode scalar value ?`
`\u{..}` names a scalar by one to six hex digits, and a surrogate or a value above 10FFFF is refused.

[P-char] `char = "'" ( ? any char except "'" and "\" ? | string-escape ) "'"`
A char is one character or one escape between single quotes, with the same escape set as a string. A single quote is
written `'\''`; `'''` is the departure `BareQuoteChar` (decision S7).

## Compounds

[P-unit] `unit = "(" ")"`
The unit is the two characters `()` with nothing between them (`( )` is a unit in no typed read).

[P-elements] `elements = skip [ value skip { "," skip value skip } [ "," skip ] ]`
Elements are values separated by commas, with an optional trailing comma and whitespace or comments between any two tokens.

[P-tuple] `tuple = "(" elements ")"`
A tuple is parentheses around elements, and one element with no comma is a tuple of one.

[P-list] `list = "[" elements "]"`
A list is square brackets around elements.

[P-map-entry] `map-entry = value skip ":" skip value`
A map entry is a key value, a colon and a value.

[P-map] `map = "{" skip [ map-entry skip { "," skip map-entry skip } [ "," skip ] ] "}"`
A map is braces around entries separated by commas, with an optional trailing comma, and its keys may be any value the key type reads.

[P-field] `field = ident skip ":" skip value`
A field is an identifier, a colon and a value.

[P-struct] `struct = "(" skip [ field skip { "," skip field skip } [ "," skip ] ] ")"`
An anonymous struct is parentheses around fields separated by commas, with an optional trailing comma.

[P-named-struct] `named-struct = ident skip struct`
A named struct puts its name before the anonymous form, and a gap of whitespace or comments is allowed between name and `(`.

[P-named-tuple] `named-tuple = ident skip tuple`
A named tuple puts its name before the tuple form (a tuple struct read as such takes no gap before the `(`, see P-tuple-struct).

[P-struct-name-check] `struct-name = ident` checked as `? equals the name the type states for itself ?`
Where the type is a struct, tuple struct, newtype struct or unit struct, its name may be left off, and when written it
must equal the type's name (a `serde` rename counts), else the text is refused; a type with no name of its own (a plain
tuple, a list, a map, an option) takes no name before its brackets.

[P-tuple-struct] `tuple-struct = [ ident ] "(" elements ")"` where `? a name is followed at once by "(", with no skip ?`
A tuple struct (a Rust tuple struct of other than one field) read as such refuses a gap between its name and its `(`.

[P-newtype-struct] `newtype-struct = [ ident skip ] "(" skip value skip [ "," skip ] ")"`
A newtype struct is one value in parentheses, its name optional, a gap allowed after the name, and a trailing comma allowed.

[P-unit-struct-word] `unit-struct-word = ident`
A unit struct is its bare name with nothing after it (`Inventory`), and a type that asks for a unit struct also reads the unit `()` (P-unit).

[P-enum-unit] `enum-unit = ident`
A unit variant of an enum is its bare name.

[P-enum-newtype] `enum-newtype = ident skip "(" skip value skip [ "," skip ] ")"`
A newtype variant is its name and one value in parentheses, a gap allowed after the name and a trailing comma allowed.

[P-enum-tuple] `enum-tuple = ident skip "(" elements ")"`
A tuple variant is its name and its elements in parentheses, a gap allowed after the name.

[P-enum-struct] `enum-struct = ident skip struct`
A struct variant is its name and an anonymous struct, a gap allowed after the name.

[P-some] `some = "Some" skip "(" skip value skip [ "," skip ] ")"`
`Some` wraps one value in parentheses, with whitespace or comments allowed before the `(` and a trailing comma allowed.

[P-none] `none = "None"`
`None` is the bare word, and it is the only way an `Option` reads empty.

[P-value] `value = unit | bool | float | int-dec | int-hex | char | string | list | map | struct | tuple | named-struct | named-tuple | some | none | ident`
The untyped value is any one of the forms above, and the type decides which it must be (a bare `ident` is a unit struct, a unit variant or `None`).

A bare number is an integer when it has no point and no exponent, and a float otherwise; a type that wants a float
reads an integer-looking `1` as a float.

## The file grammar

A `.scaffold` file is one value of a fixed shape, read by the library and not by the part's own type.

[P-file] `file = skip "[" skip [ entry skip { "," skip entry skip } [ "," skip ] ] "]" skip`
A file is a list of entries, the list's brackets bare (a trailing comma allowed), and nothing may follow the closing bracket but whitespace and comments.

[P-entry] `entry = [ "Entry" skip ] "(" skip [ entry-field skip { "," skip entry-field skip } [ "," skip ] ] ")"`
An entry is a struct, its name `Entry` optional, holding the fields below in any order, each at most once, with no field the table does not list.

[P-entry-field] `entry-field = id-field | from-field | abstract-field | with-field | parts-field | overwrites-field | drop-field | uses-field`
An entry field is exactly one of the eight below.

| Field | Written as | Type | Required |
| --- | --- | --- | --- |
| `id` | `id: "wall"` | string | yes |
| `from` | `from: "base"` | string (empty when left off, never `Some(..)`) | no |
| `abstract` | `abstract: true` | bool (false when left off) | no |
| `with` | `with: ["a", "b"]` | list of strings | no |
| `parts` | `parts: [Name("x"), Terrain]` | list of part values | no |
| `overwrites` | `overwrites: [Melee(sides: 8)]` | list of part values | no |
| `drop` | `drop: ["Opaque"]` | list of strings | no |
| `uses` | `uses: [(verb: "drink", do: [Heal(2)])]` | list of use entries | no |

[P-part-value] `part-value = value`
A part, an overwrite or an effect is any untyped value, kept as the text it was written in, and read later by its own type through the typed grammar. A part or an overwrite is captured by its end alone: the read steps over its strings, chars, comments and brackets and refuses nothing inside it, so a text that holds a departure, or is no value at all, reads with its file and is refused when it is decoded, where it is read in full. The read lexes no token of a part, its first included: where a part starts and whether another follows are found from the first byte after the whitespace and comments. An odd space there (P-ws-char's `OddSpace`) with a token after it is the part's: the part's text starts at it, its file reads, and its decode refuses it there; one with no token after it, before a `,`, a closer or the text's end, is the file's, and its file faults. A part whose end cannot be found (a string, char or block comment that does not close, or a bracket still open at the text's end) is read in full, and its file faults where the lexer refuses it. A part's name is its first token read as RON reads it, past any odd spaces and the whitespace and comments after them. An identifier is the name. A raw identifier is the name it spells (`r#Weight` is `Weight`), and its `RawIdent` is refused when the part is decoded. A part whose first token is a bracket, a string of any form, a char, a byte char or a number has no name, and its entry faults. An overwrite's name is read the same way. An overwrite is never decoded: when it is applied, its text outside its fields' values is lexed in one pass, each value stepped over by finding its end once, as a part is, so a departure there faults its entry, placed at its line and column in its file, and a departure inside a value is refused when the patched part is decoded. A lone `/` last in an overwrite's value, and an empty value (a field whose `:` is followed by a `,` or the close), is refused when the overwrite is applied, not at the decode. A field's value runs from its first token to the end of its last, and that is the text the patch writes; the odd spaces and the whitespace and comments around it are outside it. So an odd space before an overwrite's name, a field's name or a value's first token, or after a value's last token, a raw name, or any token after the overwrite's closing bracket (refused `Unexpected` at its first character, as a token after a value is) faults its entry; any other character beside a value, U+00A0 or U+3000 among them, is the value's, and its decode refuses it. A value whose end cannot be found is lexed with the rest of the overwrite. An odd space inside the value an overwrite replaces goes with that value. An effect is read in full on the way, so a departure in an effect faults its file.

[P-use-entry] `use-entry = [ "UseEntry" skip ] "(" fields ")"` with the two fields `verb: string` and `do: list of part values`, in any order, each required, each once
A use entry is a struct of a verb string and a list of effect values, its name `UseEntry` optional.

## stacking.scaffold

A file named `stacking.scaffold` is read by the same lexer with this shape. A file has that name when its name is
`stacking.scaffold` or a path whose last piece is that, the piece split off at a `/` or at a `\`:
`mods/a/stacking.scaffold` and `mods\a\stacking.scaffold` are stacking files, and a name that only ends in those letters,
`restacking.scaffold` among them, names a file of entries.

[P-stacking-file] `stacking-file = skip "[" skip [ stack-rule skip { "," skip stack-rule skip } [ "," skip ] ] "]" skip`
A stacking file is a bare list of rules, a trailing comma allowed, and nothing may follow the closing bracket but whitespace and comments.

[P-stack-rule] `stack-rule = [ "StackRule" skip ] "(" fields ")"` with the three fields `part: string`, `field: string` and `rule: rule`, in any order, each required, each once
A rule line is a struct of a part name, a field name and a rule, its name `StackRule` optional.

[P-rule-add] `rule-add = "Add" skip "(" skip "cap" skip ":" skip ( int-dec | int-hex ) skip [ "," skip ] ")"`
The `Add` rule is a struct variant with one field `cap`, a whole number that fits an `i64`.

[P-rule-step] `rule-step = "Step" skip "(" fields ")"` with the two fields `ladder: list of strings` and `neutral: string`, in any order, each required, each once
The `Step` rule is a struct variant of a ladder of words and the neutral word.
A word is a plain word (ASCII letters, digits, `_`, `.`, `+` and `-`, one at least), or text the decoder reads as
exactly one complete value with no trivia around it: `low`, `-`, `0`, `"lo"`, `'x'`, `[1, 2]`, `Some(3)` and `(1, 2)`
are words, and `a: 9`, `: 9`, `(]`, `''`, `x */ y`, `#`, `x y`, a raw string such as `r#"q"#` (a departure the decoder
refuses), `"x" /* c */`, an empty rung and one with a space before or after are not.

The `Rule` enum has these two variants and no other, and no struct has a field not named here. Whether a ladder
holds its neutral word, or twice the same word, and whether each of its rungs is a word, is a check of the library and
not a rule of the syntax: the grammar takes any string, and a ladder that fails one of the three is refused when the
stacking file is read, a fault on that file with the rule left out.

## Depth

[P-depth-limit] `depth(text) <= 128`
At most 128 of the brackets `(`, `[` and `{` are open at once while a text is read, and the 129th open bracket is refused as `TooDeep`.

A bracket counts from its opening to its closing, wherever it stands in a value, whatever the type (a list of lists, a
struct of structs, `Some(` and every named form). Brackets inside a string, a char or a comment are text and do not
count. A text read only to be skipped or captured in full (an ignored value, an effect kept as text) counts the
brackets it holds as a text read in full does. The refusal is at the span of the 129th open bracket. The count starts
at the start of each text read (decision S8): a file counts from its own start, so its list, an entry and `parts: [`
take three of the 128. A part or an overwrite captured by its end is not counted in the file's read. It decodes with
`PART_DEPTH`, three brackets, already open, so its 126th open bracket is refused, the same bracket as its
file's 129th, placed in its file. A part that reads alone from its own start can therefore be refused at its decode,
never the other way round.

## Spans

[P-span-position] `line = 1 + count of "\n" before the char; column = 1 + count of chars between the line's start and the char`
A span is the line and column of a token's first character, both counted from 1, the column in characters (a tab and a multibyte character are one each).

A line ends at `\n`. A `\r` directly before a `\n` is not a character of its line, so a position at that `\r` or at the
`\n` is the column one past the line's last character, and `"a\r\nb x"` puts the `x` at line 2, column 3. RON 0.10.1
counts that `\r` as a column, so the column of a `\n` after a `\r` is a known difference from RON (Known differences
from RON). The position of the end of the text is one past its last character. A position inside a string or a comment counts as it does anywhere
else, so a line feed inside a string starts a new line.

A span also carries the byte offset of its character, a `u32`, and so does a captured value's start (`Raw::start`). A
text longer than `u32::MAX` bytes (4 GiB less one byte) is therefore refused whole, by the error `TooLong`, before any of
it is read: a text to `from_str`, `from_part` or `Raw::decode`, and each file of a read that is within its
`Limits::file_bytes` (a file past that limit gets that limit's fault alone, never `TooLong`).
No offset saturates or wraps. A `Raw`'s start counts in the text the read was given: a whole file's for `from_str`, the
part's own text for `from_part` (a part keeps its line and column in its file, not its byte offset there), and for
`Raw::decode` the text the decoded `Raw` was captured from.

## Reading rules the grammar does not carry

These follow RON 0.10.1's reader and bind the typed and untyped reads; each is something a case can check.

- Typed unit: `()` with nothing inside. `( )` and `(/**/)` are not a unit to a type that wants one. Untyped, `( )` reads
  as an empty tuple, and `()` as the unit.
- Untyped shapes (`de/mod.rs` 281-352): `true` and `false` are bools; `Some(..)` is an option and `None` is none; `()` is
  the unit; a bare identifier is the unit; `Name(..)` and `(..)` are a struct when the first token inside is an
  identifier followed by `:` (read as a map keyed by the field names, the name dropped), and a tuple otherwise (read as a
  sequence, the name dropped, a trailing comma and `( )` giving an empty or one-element sequence); a number that has a
  point or an exponent is a float, any other is an integer; an integer that does not fit 64 bits reads as a float
  untyped (`99999999999999999999`); a hex integer past 64 bits is refused. `1e3` untyped is a float.
- Typed integers read decimal and hex (`0x`, either case of digits) with an optional `+` or `-` and no other character;
  a value out of the type's range is refused (`NumberRange`); `-0` reads as zero in any width, signed or not.
- Integers are 8 to 64 bits. An `i128` or `u128` is refused before its text is read, by serde's own default (`Custom`,
  "i128 is not supported" or "u128 is not supported"), as RON 0.10.1 refuses it without its `integer128` feature,
  which nothing `diff/` links turns on (`diff/tests/integer128.rs`). Untyped, a whole number is offered at the narrowest
  width of its sign that holds it (`parse.rs` 1479-1528): one written with `-`, `-0` included, as `i8` to `i64`, any
  other as `u8` to `u64`.
- Typed floats read a float or an integer-looking digit run.
- A byte-buffer field (`Vec<u8>` read by `deserialize_bytes`) reads a list of integers (`de/mod.rs` 483-486); a string
  or byte string there is a departure.
- A field's key is an identifier (`P-ident`); a map's key is any value its type reads; a flattened struct's keys are strings.
- `#[serde(untagged)]`, `#[serde(flatten)]` and internally tagged enums read RON's way because serde from 1.0.225
  (PR #2980) names its private module for each patch release (`__private225` and on), so that RON's `type_name`
  canary never matches. RON 0.10.1 gives serde's private `Content` buffer and its tag key a shape of their
  own only when `std::any::type_name` names `serde::__private` (`de/mod.rs` 26-27, 171-201, 855-856, 881-886), so from
  serde 1.0.225 it reads these three shapes as it reads any other value, and the decoder has no path of its own for
  them. scofflaw asks for serde 1.0.229 or newer (`Cargo.toml`, held by the test `serde_is_asked_at_its_floor`), as
  1.0.229 is the release built and tested; under a serde older than 1.0.225 RON reads them otherwise (an
  untagged `Calm` through `visit_str`, an untagged `Rec(a: 3)` as a one-entry map, an internally tagged
  `(type: "A")` with its tag a string). A case exercises each: `untagged_named_struct` (`Rec(a: 3)` is `Rec { a: 3 }`),
  `flatten_struct` and `internally_tagged_a` (a bare-word tag reads).
- An enum is read by its variant identifier then its body; a name the type does not have is refused.
- A struct field named twice, missing and not defaulted, or not in the type is refused (`deny_unknown_fields` or not, as
  the type says).

## How an entry flattens, what is checked where, and how the read is built

`docs/FORMAT.md` states how an entry flattens, with an example of each feature. Two rules it leaves to this section:
a mixin is flattened as an entry and laid on as a unit, its parts replacing whole, and only what a mixin gives itself
stacks and clashes.

The crate promises its subset of RON for what is decoded. A file's structure is checked when it is read,
and a part's text when it is decoded: the read captures each part and overwrite by finding its end alone, so a form
outside the subset inside a part reads with its file and is refused at the part's decode, placed in its file, and
the decode counts the part's brackets on from its depth in the file. A part nobody decodes is unchecked text.
An overwrite is never decoded: it is checked when it is applied, outside its fields' values, so a form
outside the subset there faults its entry, and one inside a value is refused when the patched part is decoded. A
lone `/` last in an overwrite's value, and an empty value (a field whose `:` is followed by a `,` or the close), is
refused when the overwrite is applied, not at the decode. A part whose end cannot be found faults its file, and so
does a form outside the subset in a `uses` effect.

The read is built to be fast, since a world holds thousands of entries: a file's entry list is read once, by bytes
where it can be and on scofflaw's own lexer where not, its names and part texts borrowed from the file (`scan.rs`),
each entry is flattened once and its children start from it, and the files are spread over the machine's cores when
there are enough of them to pay for the threads.

## Departures

Each row is a form RON 0.10.1 reads and the subset refuses, with the `Departure` variant that names the refusal. The
decoder refuses the form at its first character with `Refused(<variant>)`, anywhere a value, a number, a string or the
start of a text may stand, and never inside a string, a char or a comment (`"0x1"`, `// inf` and `'_'` are not
refusals). A departure in a part an overwrite rewrote is refused as well. Line numbers are of the RON 0.10.1 sources:
`parse.rs` unless the row says `de/mod.rs`, `extensions.rs` or `options.rs`.

The `Departure` names that are new here are `ByteChar`, `Base64Bytes`, and those of rulings S1 to S7: `RawIdent`,
`NonAsciiIdent`, `HexEscape`, `OddSpace`, `BareDot`, `LeadingZero`, `BareQuoteChar`. `ImplicitSome` is no name of its
own: `#![enable(implicit_some)]` is refused as `Extension`, as every extension is (decision S9).

| Departure | Example | RON reads it at |
| --- | --- | --- |
| RawString | `r"x"` | parse.rs 1096-1097, 1114-1123, 1171-1186; 851-852; de/mod.rs 347 |
| RawString | `r#"a"b"#` | parse.rs 1171-1186 (the hashes at 1172-1178); 851-852 |
| ByteString | `b"hi"` | parse.rs 1062-1064, 1072-1080; de/mod.rs 349, 479-492 |
| ByteString | `br"hi"` | parse.rs 1065-1066, 1082-1091, 1171-1186; de/mod.rs 349 |
| ByteString | `br#"hi"#` | parse.rs 1065-1066, 1082-1091, 1171-1186 |
| Base64Bytes | `"aGk="` where a byte buffer is read | parse.rs 1027-1037; de/mod.rs 479-492 |
| ByteChar | `b'a'` where an integer is read | parse.rs 297-319; de/mod.rs 348 |
| BinaryInt | `0b101` | parse.rs 257-259 (prefix), 257-282 |
| OctalInt | `0o17` | parse.rs 257-260 |
| TypeSuffix | `1i32` | parse.rs 327-423 (the suffix table at 333-382) |
| TypeSuffix | `1.5f32` | parse.rs 808-836 |
| Underscore | `1_000` | parse.rs 228-232 (digits skip the underscore), 265-272 |
| Underscore | `1_0.5` | parse.rs 790-801 |
| InfNan | `inf` | parse.rs 748-758; de/mod.rs 325-326 |
| InfNan | `+inf` | parse.rs 748-758 (`+inf` at 750); de/mod.rs 346 |
| InfNan | `-inf` | parse.rs 748-758 (`-inf` at 751); de/mod.rs 346; parse.rs 433-473 |
| InfNan | `NaN` | parse.rs 748-758; de/mod.rs 329-330 |
| InfNan | `+NaN` | parse.rs 748-758 (`+NaN` at 753); de/mod.rs 346 |
| InfNan | `-NaN` | parse.rs 748-758 (`-NaN` at 754); de/mod.rs 346 |
| InfNan | `inff32` | parse.rs 760-767; de/mod.rs 325-326 |
| InfNan | `NaNf64` | parse.rs 769-775; de/mod.rs 331-332 |
| Extension | `#![enable(unwrap_newtypes)]` | parse.rs 98-108, 701-742; extensions.rs 7; de/mod.rs 578 |
| Extension | `#![enable(unwrap_variant_newtypes)]` | parse.rs 701-742; extensions.rs 9; de/mod.rs 507-509, 948-950 |
| Extension | `#![enable(explicit_struct_names)]` | parse.rs 669-674, 701-742; extensions.rs 13 |
| Extension | `#![enable(implicit_some)]` before `(a: 5)` for an option field | parse.rs 701-742; extensions.rs 8; de/mod.rs 522-523 |
| RawIdent | `r#type` as a field, variant or unit word | parse.rs 858-865, 911-922; 28-30 |
| NonAsciiIdent | `é` as a field or variant name | parse.rs 24-26, 873-875, 937-939 |
| HexEscape | `"\x41"`, `'\x41'`, `"\xC3\xA9"` | parse.rs 1188-1199, 1224-1265 |
| OddSpace | vertical tab, form feed, U+0085, U+200E, U+200F, U+2028, U+2029 between tokens | parse.rs 32-45 |
| BareDot | `.5`, `5.`, `-.5`, `1.e3` | parse.rs 20-22, 779-806 |
| LeadingZero | `007`, `00.5` | parse.rs 265-282, 779-806 |
| BareQuoteChar | `'''` | parse.rs 487-503 |
| TooDeep | 129 nested `[` | de/mod.rs 129-147 (RON's own limit, counted by type, default at options.rs 54) |

Notes on the rows.

- A form that is two departures at once is refused by the one the lexer meets first, whatever the type: `r"aGk="`
  where a byte buffer is read (RON reads it as base64 at `parse.rs` 1042-1052) is `RawString`, not `Base64Bytes`.
- The attribute `#![enable(..)]` is read only at the start of a text, before the first value (`parse.rs` 98-108), so the
  refusal stands at that `#`. RON skips whitespace and comments between the attribute's `#`, `!`, `[`, `enable` and `(`
  (`consume_all`, `parse.rs` 706), so a `#` where the first token begins is `Extension` whatever follows it: RON reads
  an attribute there or refuses the text. A `#` anywhere else is refused by RON as well and is no departure.
- InfNan applies wherever RON reads the word as a float: a float field and an untyped position (so a bare `inf` or `NaN`
  is refused where the type asks for any value, and the word is no unit-struct name there). A variant whose name is
  `inf` or `NaN` is read by its identifier and is not this departure. A float that overflows (`1e400`) is not InfNan: it
  is a float literal that reads as infinity. Signed, InfNan is those words alone: `-infinity`, `-infx` and `+NaNa` are a
  sign before some other word, which RON refuses as well, and are `Unexpected` at the sign.
- Every suffix RON knows (`i8` to `u64` on integers, `f32` and `f64` on floats and on the words above) is TypeSuffix or,
  on `inf` and `NaN`, InfNan.
- TooDeep is the one row where the subset refuses what RON reads only once its limit is raised: RON's default limit of
  128 counts reader levels, which are more than brackets, so RON can refuse a shallower text, and the oracle raises it.
  The subset's rule is the bracket count of P-depth-limit alone.

## Known differences from RON

Each is a place where scofflaw and RON 0.10.1 differ, kept as it is on purpose, with its case and its reason. All but
one are on a text both read alike or both refuse; the one, `RawValue` in a part type, RON reads and scofflaw refuses.

- The column of a `\n` after a `\r`. The `\r` is no column (Spans), so `"a\r\nb"` puts its `\n` at 1:2,
  where RON counts the `\r` and puts it at 1:3. Case: `span_crlf_error_at_line_feed` (a `'`, a `\r` and a `\n`) is
  refused at 3:2. Reason: RON's count would move spans across the corpus.
- An error is placed at its token's start, RON's at its cursor. `Bar(a:1)` read as `Foo` is refused
  at 1:1, RON 1:4; `"\q"` at 1:2, RON 1:4; an unclosed `"abc` is `Eof` at 1:5, RON `ExpectedStringEnd` at 1:2.
  Reason: the places are `corpus/README.md`'s rules, one for each error kind. Cases: `named_struct_wrong_name_refused`
  (at the name), `string_escape_unknown_refused` (at the escape's `\`), `string_unterminated_refused` (at the end of
  the text).
- A departure's name on a text RON refuses anyway. A departure is a form RON reads (Departures), but
  the lexer names the first form it meets, so a few texts RON refuses as well carry a departure's name or another
  kind: `0x1u8` is `TypeSuffix`, a bare `.` is `BareDot`, `1._5` is `Underscore`, and a trailing `/` is `Unexpected`
  where RON says `Eof`. Reason: both refuse each text, and only the error's name differs. Cases:
  `dep_typesuffix_hex_ron_refuses` (`0x1u8`), `dep_baredot_ron_refuses` (`.`) and `dep_underscore_after_dot_ron_refuses` (`1._5`), each RON's refusal
  held by `RON_REFUSES_TOO` in `diff/tests/differential.rs`; `comment_slash_trailing_refused` (`1 /`, at the `/`),
  RON's `Eof` held by `a_trailing_slash_is_unexpected_where_ron_says_eof` in `diff/tests/known_differences.rs`.
- `ron::value::RawValue` in a part type is refused as a plain newtype, where RON captures the value's text
  (RON `de/mod.rs` 560-576). Reason: scofflaw's `Raw` takes `RawValue`'s place, and the reader is
  scofflaw's own, which knows nothing of RON's types. Case: `raw_value_in_a_part_type_is_refused_as_a_plain_newtype`
  in `diff/tests/known_differences.rs` (`(v: (5))`: RON captures ` (5)`; scofflaw reads the parentheses as a plain
  newtype's, where `RawValue` asks for a string, and refuses the `5` as `Expected`).

## Decisions on the open points

The draft left nine forms RON 0.10.1 reads that the first census did not settle. Each was decided as below.

- S1: raw identifiers are out (`RawIdent`): one spelling for each name; a Rust field named after a keyword takes a
  serde `rename`.
- S2: identifiers are ASCII (`NonAsciiIdent`): std has no XID tables, and an ASCII rule is one a fuzz can hold equal to
  RON. `name_of` in `src/flatten.rs`, which takes any alphanumeric today, follows P-ident when it moves to the lexer.
- S3: `\x` escapes are out (`HexEscape`): `\u{..}` reaches every character, and RON's run rule above 7F is easy to get
  wrong.
- S4: whitespace is space, tab, line feed and carriage return (`OddSpace`): U+200E and U+200F are invisible
  bidirectional marks, a way to make one file read as two.
- S5: a float has digits on both sides of its point (`BareDot`).
- S6: no leading zero on a whole-number part (`LeadingZero`): to some readers `010` is eight.
- S7: a single quote as a char is written `'\''` (`BareQuoteChar`), as in Rust.
- S8: depth counts from the start of each text read (P-depth-limit).
- S9: every `#![enable(..)]` is `Extension`, `implicit_some` included: the refusal stands at the `#`, before a name is
  read.

## What this document is for

Values are a strict RON subset for now: the decoder reads what is written above and refuses every departure by name.
The README's section on values points here (the sentence there is placed by hand, not written in this document).
Where this document and the decoder state the same rule, a conformance case run against both is what holds them equal.

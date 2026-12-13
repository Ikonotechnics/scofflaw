//! A `Word` compares equal to the text it holds, whichever side the text is on.

use scofflaw::Word;

#[test]
fn a_word_equals_text_on_either_side_of_the_comparison() {
    let id = Word::from("sword");
    let owned = String::from("sword");
    let other = Word::from("axe");

    // The word on the left: `str`, `&str` and `String`.
    assert!(id == *"sword");
    assert!(id == "sword");
    assert!(id == owned);
    // The text on the left, the three impls that were lost in the move.
    assert!(*"sword" == id);
    assert!("sword" == id);
    assert!(owned == id);

    // And each one tells a different text apart.
    assert!(*"sword" != other);
    assert!("sword" != other);
    assert!(owned != other);
    assert!(other != *"sword");
    assert!(other != "sword");
    assert!(other != owned);
}

//! The library tests' RON assertions, moved here whole so the library's own tests need no RON, and RON
//! stays out of the library's dependencies.

#[path = "../../tests/common/mod.rs"]
mod common;

/// From `tests/fields.rs`'s `named_fields_reads_every_byte_and_raw_string_form_ron_accepts`: the control that RON
/// itself reads each form, so each is one a part can hold. Both read the one list, `common::BYTE_AND_RAW_FORMS`.
#[test]
fn ron_reads_every_byte_and_raw_string_form_a_part_may_hold() {
    for form in common::BYTE_AND_RAW_FORMS {
        assert!(ron::from_str::<ron::Value>(form).is_ok(), "RON refuses {form}");
    }
}

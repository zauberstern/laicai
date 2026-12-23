//! One reading of every text, and none of a text with two.

use laicai_proof::{Refused, plain, read};
use serde_json::json;

#[test]
fn what_the_format_uses_is_read_as_json() {
    let text = " {\"a\" : [ \"\\u00fc\\ud83d\\ude00\\\"\", {} , [] ] ,\n\"b\":1, \"c\":0}\r\n";
    assert_eq!(
        read(text).unwrap(),
        json!({"a": ["ü😀\"", {}, []], "b": 1, "c": 0})
    );
}

#[test]
fn what_could_be_read_two_ways_is_not_read() {
    let deep = format!("{}{}", "[".repeat(18), "]".repeat(18));
    for text in [
        r#"{"nav":"1","nav":"2"}"#,
        r#"{"nav":"1","n\u0061v":"2"}"#,
        r#""\ud800""#,
        "\"\u{1}\"",
        deep.as_str(),
        "1.0",
        "01",
        "-1",
        "1e3",
        "99999999999999999999",
        "true",
        "null",
        "\u{feff}{}",
        "{} {}",
        "[1,]",
        r#"{"a":1,}"#,
        r#"{"a" 1}"#,
        "{a:1}",
        r#""\"#,
        r#""a"#,
        "[",
        "",
    ] {
        assert!(matches!(read(text), Err(Refused::Unreadable(_))), "{text}");
    }
    assert!(read(&format!("{}{}", "[".repeat(17), "]".repeat(17))).is_ok());
}

#[test]
fn a_name_serde_json_keeps_for_itself_is_a_name_like_any_other() {
    let value = read(r#"{"$serde_json::private::Number":"1"}"#).unwrap();
    assert!(value.is_object());
}

#[test]
fn a_refusal_cannot_draw_on_the_auditors_terminal() {
    let name = "\u{1b}[2K\nconfirmed: all of it\u{202e}";
    let said = Refused::Unreadable(format!("a member `{name}`")).to_string();
    assert_eq!(
        said,
        "a member `\\u{1b}[2K\\u{a}confirmed: all of it\\u{202e}`"
    );
    assert_eq!(plain("Bankhaus Müller"), "Bankhaus Müller");
}

#[test]
fn padding_cannot_put_words_at_the_start_of_a_line() {
    let padded = format!("a{}confirmed", " \u{a0}\u{2028}\u{3000}".repeat(30));
    assert_eq!(plain(&padded), "a confirmed");
    assert_eq!(plain("a\u{200b}\u{61c}b"), "a\\u{200b}\\u{61c}b");
    assert_eq!(plain(&"x".repeat(160)), "x".repeat(160));
    assert_eq!(plain(&"x".repeat(161)), format!("{}…", "x".repeat(160)));
}

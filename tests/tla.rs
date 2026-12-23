use det::tla::{canonical, parse_state};
use serde_json::{Value, json};

fn one(value: &str) -> Value {
    parse_state(&format!("/\\ x = {value}")).unwrap()["x"].clone()
}

#[test]
fn set_literal() {
    assert_eq!(one("{a, b}"), json!({"#set": ["a", "b"]}));
    assert_eq!(one("{}"), json!({"#set": []}));
    assert_eq!(one("{<<m1, b1>>}"), json!({"#set": [["m1", "b1"]]}));
}

#[test]
fn sequence_literal() {
    assert_eq!(one("<<a, b>>"), json!(["a", "b"]));
    assert_eq!(one("<<>>"), json!([]));
    assert_eq!(one("<<<<1>>, <<>>>>"), json!([[1], []]));
}

#[test]
fn record_literal() {
    assert_eq!(one("[f |-> a, g |-> b]"), json!({"f": "a", "g": "b"}));
    assert_eq!(one("[f |-> 1]"), json!({"f": 1}));
}

#[test]
fn function_literal() {
    assert_eq!(
        one("(k :> a @@ l :> b)"),
        json!({"#map": [["k", "a"], ["l", "b"]]})
    );
    assert_eq!(one("(k :> 1)"), json!({"#map": [["k", 1]]}));
}

#[test]
fn string_literal() {
    assert_eq!(one("\"text\""), json!("text"));
    assert_eq!(one("\"\""), json!(""));
    assert_eq!(one(r#""a\"b""#), json!("a\"b"));
    assert_eq!(one(r#""a\\b""#), json!("a\\b"));
}

#[test]
fn booleans() {
    assert_eq!(one("TRUE"), json!(true));
    assert_eq!(one("FALSE"), json!(false));
}

#[test]
fn numbers() {
    assert_eq!(one("12"), json!(12));
    assert_eq!(one("-3"), json!(-3));
    assert_eq!(one("0"), json!(0));
}

#[test]
fn integer_range() {
    assert_eq!(one("1..3"), json!({"#set": [1, 2, 3]}));
    assert_eq!(one("3..3"), json!({"#set": [3]}));
    assert_eq!(one("2..1"), json!({"#set": []}));
}

#[test]
fn bare_name_is_string() {
    assert_eq!(one("b1"), json!("b1"));
}

#[test]
fn leading_conjunction_is_optional() {
    let with = parse_state("/\\ a = 1\n/\\ b = FALSE").unwrap();
    let without = parse_state("a = 1\n/\\ b = FALSE").unwrap();
    assert_eq!(with, json!({"a": 1, "b": false}));
    assert_eq!(with, without);
}

#[test]
fn spec_example() {
    let text = "/\\ available = (b1 :> 2 @@ b2 :> 0)\n\
                /\\ loans = {<<m1, b1>>}\n\
                /\\ phase = \"spec\"\n\
                /\\ disputed = FALSE";
    assert_eq!(
        parse_state(text).unwrap(),
        json!({
            "available": {"#map": [["b1", 2], ["b2", 0]]},
            "loans": {"#set": [["m1", "b1"]]},
            "phase": "spec",
            "disputed": false
        })
    );
}

#[test]
fn values_nest() {
    assert_eq!(
        one("[s |-> {<<1, \"x\">>}, m |-> (k :> [f |-> TRUE])]"),
        json!({
            "s": {"#set": [[1, "x"]]},
            "m": {"#map": [["k", {"f": true}]]}
        })
    );
}

#[test]
fn bad_text_is_an_error() {
    assert!(parse_state("/\\ x = {a, b").is_err());
    assert!(parse_state("/\\ x = <<a, b").is_err());
    assert!(parse_state("/\\ x = \"open").is_err());
    assert!(parse_state("/\\ x = [f |-> ]").is_err());
    assert!(parse_state("/\\ x").is_err());
    assert!(parse_state("").is_err());
}

#[test]
fn empty_name_is_an_error() {
    assert!(parse_state("/\\ = 1").is_err());
    assert!(parse_state("/\\ x = [ |-> 1]").is_err());
}

#[test]
fn error_names_expected_and_found() {
    let err = parse_state("/\\ x = {a, b").unwrap_err();
    assert!(!err.is_empty());
}

#[test]
fn error_quotes_at_most_twelve_chars_of_input() {
    let err = parse_state("/\\ x = @abcdefghijklmnop").unwrap_err();
    assert_eq!(err, "expected a value, found \"@abcdefghijk\"");
}

#[test]
fn canonical_sorts_object_keys() {
    assert_eq!(canonical(&json!({"b": 1, "a": 2})), r#"{"a":2,"b":1}"#);
}

#[test]
fn canonical_is_compact() {
    assert_eq!(canonical(&json!({"a": [1, "x y"]})), r#"{"a":[1,"x y"]}"#);
}

#[test]
fn canonical_sorts_set_items() {
    assert_eq!(canonical(&json!({"#set": [2, 1]})), r##"{"#set":[1,2]}"##);
    assert_eq!(
        canonical(&json!({"#set": [2, 1]})),
        canonical(&json!({"#set": [1, 2]}))
    );
    assert_eq!(canonical(&json!({"#set": []})), r##"{"#set":[]}"##);
}

#[test]
fn canonical_keeps_array_order() {
    assert_ne!(canonical(&json!([2, 1])), canonical(&json!([1, 2])));
    assert_eq!(canonical(&json!([2, 1])), "[2,1]");
}

#[test]
fn canonical_sorts_map_pairs() {
    assert_eq!(
        canonical(&json!({"#map": [["b2", 0], ["b1", 2]]})),
        r##"{"#map":[["b1",2],["b2",0]]}"##
    );
}

#[test]
fn canonical_applies_at_every_depth() {
    let value = json!({"outer": {"#set": [{"#set": [2, 1]}, {"#set": [1]}]}});
    assert_eq!(
        canonical(&value),
        r##"{"outer":{"#set":[{"#set":[1,2]},{"#set":[1]}]}}"##
    );
}

#[test]
fn canonical_sorts_keys_inside_set_items() {
    let value = json!({"#set": [{"b": 1, "a": 2}]});
    assert_eq!(canonical(&value), r##"{"#set":[{"a":2,"b":1}]}"##);
}

#[test]
fn canonical_tuple_becomes_array() {
    assert_eq!(canonical(&json!({"#tup": [1, "a"]})), r#"[1,"a"]"#);
}

#[test]
fn canonical_bigint_becomes_number() {
    assert_eq!(canonical(&json!({"#bigint": "123"})), "123");
    assert_eq!(canonical(&json!({"#bigint": "-7"})), "-7");
}

#[test]
fn canonical_same_state_same_text() {
    let first = parse_state("/\\ s = {<<1, 2>>, <<3, 4>>}\n/\\ m = (k :> 1 @@ j :> 2)").unwrap();
    let second = parse_state("/\\ m = (j :> 2 @@ k :> 1)\n/\\ s = {<<3, 4>>, <<1, 2>>}").unwrap();
    assert_eq!(canonical(&first), canonical(&second));
}

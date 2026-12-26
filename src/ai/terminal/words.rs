//! From the words of a command line to the fields of an action, as its schema has them.

use crate::ai::server;
use anyhow::{Result, bail};
use serde_json::{Map, Value};
use std::io::Read as _;

/// What words without a name in front of them mean, in their order.
pub fn usual(action: &str) -> &'static [&'static str] {
    match action {
        "navigate" => &["to"],
        "click" | "hover" => &["name"],
        "type" => &["name", "text"],
        "select" => &["name", "options"],
        "press" => &["keys"],
        "find" | "wait" => &["text"],
        "evaluate" => &["script"],
        "inspect" => &["what", "filter"],
        "library" => &["what", "filter"],
        "save" => &["format"],
        "tabs" => &["do", "to"],
        "watch" => &["seconds"],
        "handoff" => &["reason"],
        _ => &[],
    }
}

pub struct Field {
    pub name: String,
    pub kind: &'static str,
    /// The words it takes, where there are only a few.
    pub choices: Vec<String>,
    pub about: String,
}

impl Field {
    /// What to write behind the name.
    pub fn takes(&self) -> String {
        if self.choices.is_empty() {
            self.kind.to_owned()
        } else {
            self.choices.join("|")
        }
    }
}

pub fn fields(schema: &Map<String, Value>) -> Vec<Field> {
    let all = schema.get("properties").and_then(Value::as_object);
    let field = |(name, about): (&String, &Value)| Field {
        name: name.clone(),
        kind: kind(about),
        choices: choices(described(schema, about)),
        about: about["description"].as_str().unwrap_or_default().to_owned(),
    };
    all.into_iter().flatten().map(field).collect()
}

/// What a field refers to, if it is described elsewhere in the schema.
fn described<'a>(schema: &'a Map<String, Value>, field: &'a Value) -> &'a Value {
    let named = field["$ref"].as_str().or_else(|| {
        let ways = field["anyOf"].as_array()?;
        ways.iter().find_map(|way| way["$ref"].as_str())
    });
    named
        .and_then(|path| path.strip_prefix("#/$defs/"))
        .and_then(|name| schema.get("$defs")?.get(name))
        .unwrap_or(field)
}

/// Choices are listed together, or one by one where each has its own explanation.
fn choices(field: &Value) -> Vec<String> {
    let listed = field["enum"].as_array().into_iter().flatten();
    let explained = field["oneOf"].as_array().into_iter().flatten();
    let explained = explained.flat_map(|one| {
        let several = one["enum"].as_array().into_iter().flatten();
        several.chain(one.get("const"))
    });
    let words = listed.chain(explained).filter_map(Value::as_str);
    words.map(str::to_owned).collect()
}

/// What a field takes. `value` is anything that is written as JSON.
fn kind(field: &Value) -> &'static str {
    let is = |wanted: &str| match &field["type"] {
        Value::String(kind) => kind == wanted,
        Value::Array(kinds) => kinds.iter().any(|kind| kind == wanted),
        _ => false,
    };
    [
        ("string", "text"),
        ("boolean", "true|false"),
        ("integer", "number"),
        ("number", "number"),
        ("array", "one,two"),
    ]
    .into_iter()
    .find_map(|(wanted, word)| is(wanted).then_some(word))
    .unwrap_or("value")
}

pub fn arguments(action: &str, words: Vec<String>) -> Result<Map<String, Value>> {
    let tool = server::tool(action)?;
    let known = fields(&tool.schema);
    let mut arguments = match &words[..] {
        [one] if one == "-" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            serde_json::from_str(&text)?
        }
        [one] if one.starts_with('{') && action != "evaluate" => serde_json::from_str(one)?,
        _ => read(action, words, &known)?,
    };
    // Whoever types sees the window; the words are enough unless a picture is asked for.
    if known.iter().any(|field| field.name == "show") {
        arguments.entry("show").or_insert_with(|| "text".into());
    }
    Ok(arguments)
}

fn read(action: &str, words: Vec<String>, known: &[Field]) -> Result<Map<String, Value>> {
    let mut arguments = Map::new();
    let mut usual = usual(action).iter();
    for word in words {
        let named = word.split_once('=').and_then(|(name, value)| {
            let field = known.iter().find(|field| field.name == name)?;
            Some((field, value))
        });
        let (field, value) = match named {
            Some(named) => named,
            None => {
                let field = usual
                    .find(|name| !arguments.contains_key(**name))
                    .and_then(|name| known.iter().find(|field| field.name == *name));
                let Some(field) = field else {
                    let names: Vec<_> = known.iter().map(|field| &field.name[..]).collect();
                    bail!(
                        "{action} has no use for {word:?}; it takes {}",
                        names.join("=, ") + "="
                    );
                };
                (field, &word[..])
            }
        };
        let value = match &field.name[..] {
            "files" | "camera" => from_here(value_of(field, value)),
            _ => value_of(field, value),
        };
        arguments.insert(field.name.clone(), value);
    }
    Ok(arguments)
}

/// Files are meant from the folder of whoever types, and the window may be in another one.
fn from_here(files: Value) -> Value {
    match files {
        Value::Array(files) => files.into_iter().map(from_here).collect(),
        Value::String(file) if !file.is_empty() => match std::path::absolute(&file) {
            Ok(whole) => whole.to_string_lossy().into(),
            Err(_) => file.into(),
        },
        other => other,
    }
}

fn value_of(field: &Field, text: &str) -> Value {
    let read = serde_json::from_str(text).ok();
    match field.kind {
        "text" => text.into(),
        "one,two" => read
            .filter(Value::is_array)
            .unwrap_or_else(|| text.split(',').map(str::trim).collect()),
        _ => read.unwrap_or_else(|| text.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn from(action: &str, words: &[&str]) -> Value {
        let words = words.iter().map(ToString::to_string).collect();
        Value::Object(arguments(action, words).unwrap())
    }

    #[test]
    fn words_become_the_fields_they_usually_are() {
        let click = json!({"name": "Send", "show": "text"});
        assert_eq!(from("click", &["Send"]), click);
        let typed = json!({"name": "Year", "text": "2026", "submit": true, "show": "text"});
        assert_eq!(from("type", &["Year", "2026", "submit=true"]), typed);
        let by_number = json!({"ref": 4, "text": "a=b", "show": "text"});
        assert_eq!(from("type", &["ref=4", "text=a=b"]), by_number);
        let look = json!({"on": ["phone", "tablet"]});
        assert_eq!(from("look", &["on=phone,tablet"]), look);
        let script = json!({"script": "x = 1"});
        assert_eq!(from("evaluate", &["x = 1"]), script);
        assert_eq!(from("look", &["{\"whole\": true}"]), json!({"whole": true}));
    }

    #[test]
    fn files_are_meant_from_here() {
        let here = std::env::current_dir().unwrap();
        let whole = |name: &str| here.join(name).to_string_lossy().into_owned();
        let settings = from("settings", &["camera=face.jpg"]);
        assert_eq!(settings["camera"], whole("face.jpg"));
        assert_eq!(from("settings", &["camera="])["camera"], "");
        let answer = from("answer", &["accept=true", "files=a.txt,b.txt"]);
        assert_eq!(answer["files"], json!([whole("a.txt"), whole("b.txt")]));
    }

    #[test]
    fn what_has_no_meaning_is_refused() {
        let refused = |action, words: &[&str]| {
            let words = words.iter().map(ToString::to_string).collect();
            arguments(action, words).unwrap_err().to_string()
        };
        assert!(refused("click", &["Send", "now"]).contains("ref="));
        assert!(refused("dance", &[]).contains("dance"));
    }

    #[test]
    fn choices_are_known() {
        let save = server::tool("save").unwrap();
        let [format] = &fields(&save.schema)[..] else {
            panic!("another field");
        };
        assert_eq!(format.takes(), "pdf|mhtml|jpeg|view");
    }

    #[test]
    fn every_usual_word_is_a_field() {
        for (name, _) in server::names() {
            let known = fields(&server::tool(name).unwrap().schema);
            for word in usual(name) {
                assert!(
                    known.iter().any(|field| field.name == *word),
                    "{name} {word}"
                );
            }
        }
    }
}

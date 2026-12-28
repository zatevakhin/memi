//! Package definition files: JSON, YAML or TOML, chosen by the file extension. Every format
//! is parsed into the same `serde_json::Value`, so what follows (validation, storage,
//! versions, the control protocol and MCP) never sees a format.

use std::path::Path;

use serde_json::Value;

use crate::error::{Error, Result};

const SUPPORTED: &str = "`.json`, `.yaml`, `.yml` and `.toml`";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Yaml,
    Toml,
}

impl Format {
    /// The format named by the path's extension (case-insensitive); nothing else is inspected.
    pub fn of(path: &Path) -> Result<Self> {
        let extension = path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("json") => Ok(Self::Json),
            Some("yaml" | "yml") => Ok(Self::Yaml),
            Some("toml") => Ok(Self::Toml),
            _ => Err(Error::usage(format!(
                "unsupported package file {}: the extension must be one of {SUPPORTED}",
                path.display()
            ))),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
        }
    }
}

/// A syntax error with its position (1-based) where the parser gives one.
#[derive(Debug)]
pub struct ParseError {
    pub line: Option<usize>,
    pub column: Option<usize>,
    pub message: String,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match (self.line, self.column) {
            (Some(line), Some(column)) => {
                write!(f, "line {line}, column {column}: {}", self.message)
            }
            _ => f.write_str(&self.message),
        }
    }
}

/// Parses `text` in `format` into a JSON value. Integers stay integers and floats stay
/// floats. A bare TOML date or time becomes the string JSON would hold.
pub fn parse(format: Format, text: &str) -> std::result::Result<Value, ParseError> {
    match format {
        Format::Json => serde_json::from_str::<JsonValue<true>>(text)
            .map(|strict| strict.0)
            .map_err(|error| ParseError {
                line: Some(error.line()),
                column: Some(error.column()),
                message: strip_position(&error.to_string(), error.line(), error.column()),
            }),
        Format::Yaml => yaml_serde::from_str::<JsonValue<true>>(text)
            .map(|strict| strict.0)
            .map_err(|error| {
                let location = error.location();
                let message = error.to_string();
                ParseError {
                    line: location.as_ref().map(|location| location.line()),
                    column: location.as_ref().map(|location| location.column()),
                    message: match &location {
                        Some(location) => {
                            strip_position(&message, location.line(), location.column())
                        }
                        None => message,
                    },
                }
            }),
        Format::Toml => {
            let value = toml::from_str::<toml::Value>(text).map_err(|error| {
                let (line, column) = error.span().map(|span| position(text, span.start)).unzip();
                ParseError {
                    line,
                    column,
                    message: error.message().to_string(),
                }
            })?;
            from_toml(value).map_err(|message| ParseError {
                line: None,
                column: None,
                message,
            })
        }
    }
}

/// Decode JSON without confusing literal object keys with serde_json's number token.
/// Package files additionally reject repeated keys and normalize floats across formats.
pub struct JsonValue<const PACKAGE: bool = false>(pub Value);

enum JsonKey {
    Name(String),
    NumberToken,
}

impl<'de> serde::Deserialize<'de> for JsonKey {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct Visit;

        impl<'de> serde::de::Visitor<'de> for Visit {
            type Value = JsonKey;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a string key")
            }

            fn visit_newtype_struct<D: serde::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> std::result::Result<JsonKey, D::Error> {
                serde::Deserialize::deserialize(deserializer).map(JsonKey::Name)
            }

            fn visit_str<E: serde::de::Error>(self, key: &str) -> std::result::Result<JsonKey, E> {
                if key == "$serde_json::private::Number" {
                    Ok(JsonKey::NumberToken)
                } else {
                    Err(E::invalid_value(serde::de::Unexpected::Str(key), &self))
                }
            }
        }

        // A real key enters the newtype; serde_json's synthetic number key
        // visits the string directly. Keep the two distinct for duplicate checks.
        deserializer.deserialize_newtype_struct("JsonKey", Visit)
    }
}

impl<'de, const PACKAGE: bool> serde::Deserialize<'de> for JsonValue<PACKAGE> {
    fn deserialize<D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        struct Visit<const PACKAGE: bool>;

        impl<'de, const PACKAGE: bool> serde::de::Visitor<'de> for Visit<PACKAGE> {
            type Value = Value;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any JSON value")
            }

            fn visit_bool<E>(self, v: bool) -> std::result::Result<Value, E> {
                Ok(Value::Bool(v))
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Value, E> {
                Ok(Value::from(v))
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Value, E> {
                Ok(Value::from(v))
            }

            fn visit_f64<E: serde::de::Error>(self, v: f64) -> std::result::Result<Value, E> {
                // YAML `.nan` and `.inf` have no JSON form; refuse them rather than read null.
                serde_json::Number::from_f64(v)
                    .map(Value::Number)
                    .ok_or_else(|| E::custom(format!("{v} is not a finite number")))
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Value, E> {
                Ok(Value::String(v.to_string()))
            }

            fn visit_string<E>(self, v: String) -> std::result::Result<Value, E> {
                Ok(Value::String(v))
            }

            fn visit_unit<E>(self) -> std::result::Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_none<E>(self) -> std::result::Result<Value, E> {
                Ok(Value::Null)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Value, A::Error> {
                let mut items = Vec::new();
                while let Some(JsonValue::<PACKAGE>(item)) = seq.next_element()? {
                    items.push(item);
                }
                Ok(Value::Array(items))
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Value, A::Error> {
                let mut object = serde_json::Map::new();
                while let Some(key) = map.next_key::<JsonKey>()? {
                    let key = match key {
                        JsonKey::Name(key) => key,
                        JsonKey::NumberToken => {
                            let token: String = map.next_value()?;
                            if PACKAGE {
                                // Keep the same finite float representation as YAML and TOML.
                                let number =
                                    token.parse::<f64>().map_err(serde::de::Error::custom)?;
                                return self.visit_f64(number);
                            }
                            return token
                                .parse::<serde_json::Number>()
                                .map(Value::Number)
                                .map_err(serde::de::Error::custom);
                        }
                    };
                    let JsonValue::<PACKAGE>(value) = map.next_value()?;
                    if PACKAGE && object.contains_key(&key) {
                        return Err(serde::de::Error::custom(format!("duplicate name `{key}`")));
                    }
                    object.insert(key, value);
                }
                Ok(Value::Object(object))
            }
        }

        deserializer
            .deserialize_any(Visit::<PACKAGE>)
            .map(JsonValue)
    }
}

/// Reads a package definition file as a JSON value, naming the file and format in errors.
pub fn load(path: &Path) -> Result<Value> {
    load_with_paths(path).map(|(value, _)| value)
}

pub(crate) fn load_with_paths(path: &Path) -> Result<(Value, Vec<String>)> {
    let format = Format::of(path)?;
    let text = std::fs::read_to_string(path).map_err(|error| {
        Error::usage(format!(
            "cannot read package file {}: {error}",
            path.display()
        ))
    })?;
    let mut definition = parse(format, &text).map_err(|error| {
        Error::usage(format!(
            "invalid package file {} ({}): {error}",
            path.display(),
            format.name()
        ))
    })?;
    let body = definition
        .as_object_mut()
        .ok_or_else(|| Error::usage("expected a package object"))?;
    // Empty operation maps disappear when the storage definition is serialized.
    if body.contains_key("operations") {
        return Err(Error::usage(
            "package `operations` is not accepted; use `lua_files`",
        ));
    }
    if body.contains_key("lua") {
        return Err(Error::usage("use `lua_files` in a package file, not `lua`"));
    }
    let mut lua_paths = Vec::new();
    if let Some(files) = body.remove("lua_files") {
        let files = files
            .as_array()
            .ok_or_else(|| Error::usage("`lua_files` must list relative Lua file paths"))?;
        let sources = files
            .iter()
            .enumerate()
            .map(|(index, source)| {
                let source = source.as_str().filter(|s| !s.is_empty()).ok_or_else(|| {
                    Error::usage(format!("lua_files[{index}] must be a relative file path"))
                })?;
                lua_paths.push(source.to_owned());
                read_program(path, source)
            })
            .collect::<Result<Vec<_>>>()?;
        body.insert("lua".into(), serde_json::json!(sources));
    }
    Ok((definition, lua_paths))
}

/// Resolve a source reference only at the CLI boundary. No server path calls this helper.
fn read_program(definition: &Path, source: &str) -> Result<String> {
    use cap_std::{
        ambient_authority,
        fs::{Dir, OpenOptions, OpenOptionsExt},
    };
    use std::{io::Read, path::Component};

    let invalid = |reason: &str| {
        Error::usage(format!("lua_files: {source}: {reason}"))
            .with_details(serde_json::json!({"path":source,"reason":reason}))
    };
    let source = Path::new(source);
    if source
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return Err(invalid("expected a relative file path without traversal"));
    }
    let base = definition
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = Dir::open_ambient_dir(base, ambient_authority())
        .map_err(|_| invalid("cannot open the definition directory"))?;
    // Do not block opening a FIFO before checking the opened file's type.
    let file = dir
        .open_with(
            source,
            OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK),
        )
        .map_err(|_| invalid("cannot open source within the definition directory"))?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(invalid("source must be a regular file"));
    }
    let max = crate::ops::lua::SOURCE_BYTES;
    let mut bytes = Vec::new();
    file.take((max + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid("cannot read source"))?;
    if bytes.len() > max {
        return Err(invalid(&crate::ops::lua::source_limit_message()));
    }
    String::from_utf8(bytes).map_err(|_| invalid("source must be UTF-8 text"))
}

/// 1-based line and column (in characters) of a byte offset.
fn position(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = text.get(..offset).unwrap_or(text);
    let line = before.matches('\n').count() + 1;
    let column = before
        .rsplit('\n')
        .next()
        .map_or(0, |last| last.chars().count())
        + 1;
    (line, column)
}

/// The parsers put the reported position into the message (at its end, or for a libyaml
/// error before its context); ours is reported once, up front, so that one is removed.
fn strip_position(message: &str, line: usize, column: usize) -> String {
    let marker = format!(" at line {line} column {column}");
    match message.strip_suffix(&marker) {
        Some(stripped) => stripped.to_string(),
        None => message.replacen(&marker, "", 1),
    }
}

fn from_toml(value: toml::Value) -> std::result::Result<Value, String> {
    Ok(match value {
        toml::Value::String(text) => Value::String(text),
        toml::Value::Integer(number) => Value::from(number),
        toml::Value::Float(number) => serde_json::Number::from_f64(number)
            .map(Value::Number)
            .ok_or_else(|| format!("{number} is not a finite number"))?,
        toml::Value::Boolean(flag) => Value::Bool(flag),
        toml::Value::Datetime(datetime) => Value::String(datetime.to_string()),
        toml::Value::Array(items) => Value::Array(
            items
                .into_iter()
                .map(from_toml)
                .collect::<std::result::Result<_, _>>()?,
        ),
        toml::Value::Table(table) => Value::Object(
            table
                .into_iter()
                .map(|(key, value)| from_toml(value).map(|value| (key, value)))
                .collect::<std::result::Result<_, _>>()?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;

    const JSON: &str = r#"{"name":"demo","n":3,"f":1.5,"ok":true,"list":[1,"a"],"nest":{"k":"v"}}"#;
    const YAML: &str = "name: demo\nn: 3\nf: 1.5\nok: true\nlist: [1, a]\nnest:\n  k: v\n";
    const TOML: &str =
        "name = \"demo\"\nn = 3\nf = 1.5\nok = true\nlist = [1, \"a\"]\n[nest]\nk = \"v\"\n";

    #[test]
    fn the_three_formats_give_the_same_value() {
        let expected: Value = serde_json::from_str(JSON).unwrap();
        assert_eq!(parse(Format::Json, JSON).unwrap(), expected);
        assert_eq!(parse(Format::Yaml, YAML).unwrap(), expected);
        assert_eq!(parse(Format::Toml, TOML).unwrap(), expected);
        let with_number_key =
            parse(Format::Json, r#"{"$serde_json::private::Number":"1.5"}"#).unwrap();
        assert_eq!(with_number_key["$serde_json::private::Number"], "1.5");
        // Integers stay integers, floats stay floats.
        let value = parse(Format::Toml, "a = 2\nb = 2.0\n").unwrap();
        assert!(value["a"].is_i64() && value["b"].is_f64());
        let value = parse(Format::Yaml, "a: 2\nb: 2.0\n").unwrap();
        assert!(value["a"].is_i64() && value["b"].is_f64());
    }

    #[test]
    fn a_bare_toml_date_is_its_text() {
        let value = parse(Format::Toml, "d = 2026-01-02\n").unwrap();
        assert_eq!(value, json!({"d": "2026-01-02"}));
    }

    #[test]
    fn extensions_choose_the_format() {
        for (name, format) in [
            ("a.json", Format::Json),
            ("a.JSON", Format::Json),
            ("a.yaml", Format::Yaml),
            ("a.yml", Format::Yaml),
            ("a.toml", Format::Toml),
            ("dir.d/a.TOML", Format::Toml),
        ] {
            assert_eq!(Format::of(&PathBuf::from(name)).unwrap(), format, "{name}");
        }
        for name in ["a.txt", "a", "-", "a.json.bak", ".json"] {
            let error = Format::of(&PathBuf::from(name)).unwrap_err();
            let message = error.to_string();
            assert!(
                message.contains(".json") && message.contains(".yml") && message.contains(".toml"),
                "{name}: {message}"
            );
        }
    }

    #[test]
    fn errors_carry_line_and_column() {
        let error = parse(Format::Json, "{\n  \"a\": ,\n}").unwrap_err();
        assert_eq!((error.line, error.column), (Some(2), Some(8)));
        let error = parse(Format::Toml, "name = \"a\"\nbad line\n").unwrap_err();
        assert_eq!(error.line, Some(2));
        assert!(error.column.is_some());
        let error = parse(Format::Yaml, "a: [1, 2\nb: c\n").unwrap_err();
        assert_eq!((error.line, error.column), (Some(2), Some(2)));
        // The position is given once; the context's own position stays.
        assert_eq!(
            error.to_string(),
            "line 2, column 2: did not find expected ',' or ']', while parsing a flow sequence \
             at line 1 column 4"
        );
        let error = parse(Format::Json, "{\"a\": }").unwrap_err();
        assert_eq!(error.to_string(), "line 1, column 7: expected value");
    }

    #[test]
    fn a_yaml_value_without_a_json_form_is_refused() {
        for text in [
            "a: .nan\n",
            "a: .inf\n",
            "a: -.inf\n",
            "a: !tag x\n",
            "[1]: a\n",
        ] {
            assert!(parse(Format::Yaml, text).is_err(), "{text}");
        }
        // YAML 1.2: `yes` and `no` are strings, not booleans.
        assert_eq!(
            parse(Format::Yaml, "a: yes\nb: no\n").unwrap(),
            json!({"a": "yes", "b": "no"})
        );
    }

    #[test]
    fn a_repeated_key_is_refused_in_every_format() {
        for (format, text) in [
            (Format::Json, "{\"a\":1,\n \"a\":2}"),
            (Format::Yaml, "a: 1\na: 2\n"),
            (Format::Toml, "a = 1\na = 2\n"),
        ] {
            assert!(parse(format, text).is_err(), "{format:?}");
        }
        let error = parse(Format::Json, "{\"a\":{\"b\":1,\n \"b\":2}}").unwrap_err();
        assert!(error.to_string().contains("duplicate name `b`"), "{error}");
        assert_eq!(error.line, Some(2));
    }

    #[test]
    fn position_counts_characters() {
        assert_eq!(position("ab\ncé x", 6), (2, 3));
        assert_eq!(position("abc", 99), (1, 4));
    }
}

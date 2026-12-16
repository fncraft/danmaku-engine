//! Turn loader failures into messages an author can act on: the line of
//! their own script, the call it came from and, for typos, a suggestion.

/// The author-facing name of a command, as written in Lua.
pub(super) fn call_name(row: &serde_json::Map<String, serde_json::Value>) -> String {
    let op = row.get("op").and_then(|v| v.as_str()).unwrap_or("command");
    match op {
        "shot" => format!(
            "{}()",
            row.get("shape").and_then(|v| v.as_str()).unwrap_or("shot")
        ),
        "reaction" => "on()".into(),
        "move" => "move()".into(),
        "ability" => "ability()".into(),
        "clip" => "animation()".into(),
        "phase" => "boss phase".into(),
        "end" => "stage_clear()".into(),
        "clear" => "wait_clear()".into(),
        "pattern" | "stage" | "game" | "difficulty" | "effects" | "ui" | "player" | "weapon"
        | "enemy" | "sprite" | "background" | "wait" | "music" | "say" | "wave" | "boss" => {
            format!("{op}()")
        }
        _ => op.into(),
    }
}

/// Fields the API fills in from positional arguments, which authors never
/// type inside the options table.
fn hidden(call: &str, field: &str) -> bool {
    matches!(field, "shape" | "kind" | "speaker" | "text" | "event")
        || (field == "name" && matches!(call, "enemy()" | "sprite()"))
}

/// Rephrase a serde error for a row that failed to deserialize.
pub(super) fn explain(
    call: &str,
    row: &serde_json::Map<String, serde_json::Value>,
    err: &serde_json::Error,
) -> String {
    let message = err.to_string();
    if let Some(rest) = message.strip_prefix("unknown field `") {
        let (field, rest) = rest.split_once('`').unwrap_or((rest, ""));
        let expected: Vec<&str> = rest
            .split('`')
            .skip(1)
            .step_by(2)
            .map(|name| if name == "repeat" { "repeats" } else { name })
            .collect();
        let mut text = format!("{call} has no option `{field}`.");
        if let Some(best) = suggest(field, expected.iter().copied().filter(|n| !hidden(call, n))) {
            text += &format!(" Did you mean `{best}`?");
        } else {
            let shown: Vec<_> = expected
                .iter()
                .filter(|name| !hidden(call, name))
                .map(|name| format!("`{name}`"))
                .collect();
            if !shown.is_empty() {
                text += &format!(" Options: {}.", shown.join(", "));
            }
        }
        return text;
    }
    if let Some(rest) = message.strip_prefix("missing field `") {
        let field = rest.split('`').next().unwrap_or(rest);
        return format!("{call} needs `{field}`, like {field} = ...");
    }
    if let Some(rest) = message.strip_prefix("unknown variant `") {
        let (value, rest) = rest.split_once('`').unwrap_or((rest, ""));
        let choices: Vec<_> = rest.split('`').skip(1).step_by(2).collect();
        let field = row
            .iter()
            .find(|(_, v)| v.as_str() == Some(value))
            .map(|(k, _)| format!(" for `{k}`"))
            .unwrap_or_default();
        let quoted: Vec<_> = choices.iter().map(|c| format!("\"{c}\"")).collect();
        return format!(
            "{call} does not accept \"{value}\"{field}. Use {}.",
            quoted.join(" or ")
        );
    }
    // "invalid value: integer `300`, expected u8"
    // "invalid type: string \"fast\", expected u16"
    for prefix in ["invalid value: ", "invalid type: "] {
        let Some(rest) = message.strip_prefix(prefix) else {
            continue;
        };
        let Some((found, expected)) = rest.split_once(", expected ") else {
            continue;
        };
        let value = found
            .split_once(' ')
            .map(|(_, v)| v.trim_matches(|c| c == '`' || c == '"'))
            .unwrap_or(found);
        let field = row
            .iter()
            .filter(|(k, _)| k.as_str() != "op")
            .find(|(_, v)| match v {
                serde_json::Value::String(s) => s == value,
                other => other.to_string().as_str() == value,
            })
            .map(|(k, _)| format!("`{k}`"))
            .unwrap_or_else(|| "an option".into());
        let wanted = match expected.split_whitespace().next().unwrap_or(expected) {
            "u8" => "a whole number from 0 to 255".into(),
            "u16" => "a whole number from 0 to 65535".into(),
            "u32" => "a whole number from 0 to 4294967295".into(),
            "i16" => "a whole number from -32768 to 32767".into(),
            _ => expected.to_owned(),
        };
        let wanted = match wanted.as_str() {
            "a boolean" => "true or false".to_owned(),
            "a string" => "text in quotes".to_owned(),
            _ => wanted,
        };
        return format!("{call}: {field} is {value}, but it should be {wanted}.");
    }
    format!("{call}: {message}")
}

/// The closest candidate to a misspelt word, if any is close enough.
pub(super) fn suggest<'a>(
    word: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let limit = (word.chars().count() / 3).max(1);
    candidates
        .into_iter()
        .map(|c| (distance(&word.to_lowercase(), &c.to_lowercase()), c))
        .filter(|(d, _)| *d <= limit)
        .min_by_key(|(d, _)| *d)
        .map(|(_, c)| c)
}

/// Edit distance where swapping two neighbouring letters counts as one edit.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut d = vec![vec![0; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in d[0].iter_mut().enumerate() {
        *cell = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// The message of a Lua failure, without mlua's prefixes or traceback, plus a
/// hint for the most common slip: a misspelt function name.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn lua_message(err: &mlua::Error, globals: &[String]) -> String {
    let text = match err {
        mlua::Error::RuntimeError(m) => m.clone(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::MemoryError(_) => "the script uses more than 16 MiB of memory".into(),
        mlua::Error::CallbackError { cause, .. } => return lua_message(cause, globals),
        mlua::Error::WithContext { cause, .. } => return lua_message(cause, globals),
        other => other.to_string(),
    };
    let mut text = text
        .split("\nstack traceback:")
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_owned();
    for marker in ["(global '", "(field '"] {
        let Some(start) = text.find(marker) else {
            continue;
        };
        let rest = &text[start + marker.len()..];
        let Some(end) = rest.find('\'') else { continue };
        let missing = &rest[..end];
        if !text.contains("attempt to call a nil value") {
            break;
        }
        let hint = match suggest(missing, globals.iter().map(String::as_str)) {
            Some(best) => format!(". Did you mean `{best}`?"),
            None if marker == "(global '" => {
                format!(
                    ". `{missing}` is not a function here. Check the spelling, or define it before you use it"
                )
            }
            None => format!(". `{missing}` is not available in danmaku scripts"),
        };
        text += &hint;
        break;
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggests_close_names() {
        assert_eq!(
            suggest("speeed", ["count", "speed", "spread"]),
            Some("speed")
        );
        assert_eq!(suggest("patern", ["pattern", "hold"]), Some("pattern"));
        assert_eq!(suggest("rign", ["fan", "ring", "rain"]), Some("ring"));
        assert_eq!(suggest("zzz", ["count", "speed"]), None);
    }
}

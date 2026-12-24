//! Tab snippets. `$0` marks where the cursor lands; `$1` is selected text (the first placeholder).

pub const SNIPPETS: &[(&str, &str, &str)] = &[
    ("chill", "#define CHILL\n\n$0", "the secret first line"),
    ("app", "app {\n  name: \"$0\"\n}", "name your app"),
    (
        "get",
        "get \"/$0\" {\n  page(\"\") {\n    \n  }\n}",
        "a page route",
    ),
    (
        "post",
        "post \"/$0\" {\n  \n  redirect \"/\", \"Saved.\"\n}",
        "a form handler",
    ),
    (
        "model",
        "model $0 {\n  name: text required\n}",
        "a database model",
    ),
    ("resource", "resource $0", "every page for a model"),
    ("page", "page \"$0\" {\n  \n}", "set the page title"),
    ("hero", "hero \"$0\", \"\"", "a big intro"),
    ("card", "card {\n  $0\n}", "a box with a border"),
    ("grid", "grid {\n  $0\n}", "cards in columns"),
    ("columns", "columns 2 {\n  $0\n}", "this many columns"),
    ("row", "row {\n  $0\n}", "items side by side"),
    ("live", "live {\n  $0\n}", "keeps itself up to date"),
    (
        "popup",
        "popup \"$0\" {\n  \n}",
        "a button that opens a window",
    ),
    (
        "form",
        "form \"/$0\" {\n  field \"name\"\n  submit \"Save\"\n}",
        "a form",
    ),
    ("mform", "form $0, to: \"/\"", "a form for a model"),
    ("table", "table $0", "a table of records"),
    ("style", "style $0 {\n  \n}", "how something looks"),
    (
        "theme",
        "theme {\n  color: $0\n}",
        "the look of the whole app",
    ),
    (
        "test",
        "test \"$0\" {\n  $page = visit(\"/\")\n  expect $page.status == 200\n}",
        "check that something works",
    ),
    (
        "chart",
        "chart [$0], title: \"\"",
        "numbers as bars or a line",
    ),
    (
        "every",
        "every $0 minutes {\n  \n}",
        "do this again and again",
    ),
    ("fn", "fn $0() {\n  \n}", "a function"),
    ("if", "if $0 {\n  \n}", "if"),
    ("ife", "if $0 {\n  \n} else {\n  \n}", "if / else"),
    ("unless", "unless $0 {\n  \n}", "unless"),
    (
        "match",
        "match $0 {\n  1 => \"one\"\n  else => \"many\"\n}",
        "pick what fits",
    ),
    ("for", "for $item in $0 {\n  \n}", "loop over a list"),
    ("repeat", "repeat $0 {\n  \n}", "do it this many times"),
    ("while", "while $0 {\n  \n}", "loop while true"),
    (
        "find",
        "$0 = Model.find($id)\nunless $0 {\n  not_found()\n}",
        "load a record or 404",
    ),
    (
        "crud",
        "model $0 {\n  title: text required\n}\n\nresource Thing",
        "a model and all its pages",
    ),
];

pub fn find(word: &str) -> Option<&'static str> {
    SNIPPETS
        .iter()
        .find(|(k, _, _)| *k == word)
        .map(|(_, body, _)| *body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_snippet_becomes_working_code() {
        for (name, body, _) in SNIPPETS {
            let code = match *name {
                "find" => body.replace("$0", "$x"),
                "model" | "resource" | "mform" | "crud" => body.replace("$0", "Thing"),
                "fn" => body.replace("$0", "go"),
                "style" => body.replace("$0", "card"),
                "theme" => body.replace("$0", "red"),
                "app" | "get" | "post" | "page" | "hero" | "popup" | "form" | "test" => {
                    body.replace("$0", "x")
                }
                "if" | "ife" | "unless" | "for" | "while" | "match" | "repeat" | "table" => {
                    body.replace("$0", "$x")
                }
                _ => body.replace("$0", ""),
            };
            let parsed = rebecca_core::chill::parser::parse(&code);
            assert!(
                parsed.errors.is_empty(),
                "{name}: {:?}\n{code}",
                parsed.errors
            );
        }
    }
}

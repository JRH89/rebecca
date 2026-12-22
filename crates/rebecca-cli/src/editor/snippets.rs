//! Tab snippets. `$0` marks where the cursor lands; `$1` is selected text (the first placeholder).

pub const SNIPPETS: &[(&str, &str, &str)] = &[
    ("chill", "#define CHILL\n\n$0", "the secret first line"),
    ("app", "app({ name: \"$0\", color: \"purple\" })", "name and color your app"),
    ("get", "get \"/$0\" {\n  page(\"\") {\n    \n  }\n}", "a page route"),
    ("post", "post \"/$0\" {\n  \n  redirect(\"/\", \"Saved.\")\n}", "a form handler"),
    ("model", "model $0 {\n  name: text required\n}", "a database model"),
    ("page", "page(\"$0\") {\n  \n}", "set the page title"),
    ("hero", "hero(\"$0\", \"\")", "a big intro"),
    ("card", "card {\n  $0\n}", "a box with a border"),
    ("grid", "grid {\n  $0\n}", "cards in columns"),
    ("row", "row {\n  $0\n}", "items side by side"),
    ("form", "form(\"/$0\") {\n  field(\"name\")\n  submit(\"Save\")\n}", "a form"),
    ("mform", "form($0, \"/\")", "a form for a model"),
    ("table", "table($0)", "a table of records"),
    ("fn", "fn $0() {\n  \n}", "a function"),
    ("if", "if $0 {\n  \n}", "if"),
    ("ife", "if $0 {\n  \n} else {\n  \n}", "if / else"),
    ("unless", "unless $0 {\n  \n}", "unless"),
    ("for", "for $item in $0 {\n  \n}", "loop over a list"),
    ("while", "while $0 {\n  \n}", "loop while true"),
    ("find", "$0 = Model.find($id)\nunless $0 {\n  not_found()\n}", "load a record or 404"),
    ("crud", "get \"/things\" {\n  page(\"Things\") {\n    table(Thing.all())\n  }\n}\n\npost \"/things\" {\n  $thing = Thing.create($form)\n  redirect(\"/things\", \"Added.\")\n}$0", "list and create"),
];

pub fn find(word: &str) -> Option<&'static str> {
    SNIPPETS
        .iter()
        .find(|(k, _, _)| *k == word)
        .map(|(_, body, _)| *body)
}

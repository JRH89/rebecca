//! One line about everything in the language: how it's written, and what it does. Editors,
//! `rebecca chill <name>` and tests all read this table, and a test keeps it complete.

use super::style::{props, theme, ELEMENTS, LOOKS, STATES};

/// Name, how to write it, what it does.
pub type Doc = (&'static str, &'static str, &'static str);

pub const ELEMENT_DOCS: &[Doc] = &[
    (
        "page",
        "page \"Title\" { ... }",
        "A page. The title goes in the browser's tab. `description:` is for search results, and `image:` for links that people share.",
    ),
    ("heading", "heading \"Text\"", "A big title."),
    ("subheading", "subheading \"Text\"", "A smaller title."),
    (
        "text",
        "text \"Words\"",
        "A paragraph. A string on its own line does the same.",
    ),
    ("muted", "muted \"Words\"", "Quiet text."),
    ("small", "small \"Words\"", "Small, quiet text."),
    ("strong", "strong \"Words\"", "Bold text."),
    (
        "code",
        "code \"let me show you\"",
        "Text exactly as written, in a dark box.",
    ),
    ("quote", "quote \"Words\"", "A quotation."),
    ("card", "card { ... }", "A box with an edge and a shadow."),
    (
        "grid",
        "grid { ... }",
        "As many columns as fit. Great for cards.",
    ),
    (
        "columns",
        "columns 3 { ... }",
        "This many columns, or one on a phone.",
    ),
    ("row", "row { ... }", "Things side by side."),
    (
        "stack",
        "stack { ... }",
        "Things on top of each other, evenly spaced.",
    ),
    ("center", "center { ... }", "Everything in the middle."),
    (
        "narrow",
        "narrow { ... }",
        "A slim column in the middle. Good for forms.",
    ),
    (
        "live",
        "live { ... }",
        "Keeps what's inside up to date, for everyone looking, whenever something changes.",
    ),
    ("box", "box { ... }", "A softly tinted box."),
    (
        "list",
        "list [\"a\", \"b\"]",
        "Bullet points. Or use `list { item \"a\" }`.",
    ),
    ("item", "item \"Words\"", "One bullet point in a `list`."),
    (
        "badge",
        "badge \"New\", \"success\"",
        "A little pill. Can be success, danger or warning.",
    ),
    (
        "empty",
        "empty \"Nothing here yet.\"",
        "What to show when there's nothing to show.",
    ),
    ("spacer", "spacer", "Some empty space."),
    ("divider", "divider", "A line across the page."),
    (
        "section",
        "section \"Title\", id: \"about\" { ... }",
        "Part of a page. Link to it with \"#about\".",
    ),
    (
        "hero",
        "hero \"Big words\", \"Smaller words\" { ... }",
        "The big welcome at the top of a page.",
    ),
    (
        "alert",
        "alert \"Careful!\", \"warning\"",
        "A message that stands out.",
    ),
    (
        "details",
        "details \"Question\" { ... }",
        "Hidden until someone opens it.",
    ),
    (
        "popup",
        "popup \"Open me\" { ... }",
        "A button that opens a window on top of the page.",
    ),
    (
        "stat",
        "stat \"Visitors\", 42",
        "A big number with a label.",
    ),
    (
        "avatar",
        "avatar \"Ada Lovelace\"",
        "A round picture with someone's initials.",
    ),
    (
        "link",
        "link \"Home\", to: \"/\"",
        "A link. `link \"/post/1\" { ... }` makes a whole block clickable.",
    ),
    (
        "button",
        "button \"Go\", to: \"/next\"",
        "A link that looks like a button. `post: \"/like\"` sends a form instead.",
    ),
    (
        "image",
        "image \"/public/cat.jpg\", \"A cat\"",
        "A picture, and what it shows.",
    ),
    (
        "table",
        "table $rows, [\"name\", \"email\"]",
        "A table of records, with the columns you pick.",
    ),
    (
        "form",
        "form \"/save\" { ... }",
        "A form. `form Post` makes every field for a model, and `form $post` edits one.",
    ),
    (
        "field",
        "field \"email\", \"Your email\", type: \"email\"",
        "A box to type in.",
    ),
    (
        "textarea",
        "textarea \"bio\", \"About you\"",
        "A big box to type in.",
    ),
    (
        "checkbox",
        "checkbox \"agree\", \"I agree\"",
        "A box to tick.",
    ),
    (
        "select",
        "select \"size\", options: [\"S\", \"M\"]",
        "Pick one from a list.",
    ),
    ("submit", "submit \"Save\"", "The button that sends a form."),
    (
        "pagination",
        "pagination $page, \"/posts\"",
        "Previous and next, for `Post.paginate(...)`.",
    ),
    (
        "progress",
        "progress 3, max: 10, label: \"Done\"",
        "A bar that fills up.",
    ),
    (
        "chart",
        "chart { Mon: 3, Tue: 5 }, title: \"Cakes\"",
        "Numbers as bars or a line. For records, `x: .name` names them and `y: .price` is the number, or `count: .kind` counts them. Also `type:` (columns, bars, line, area) and `unit:`.",
    ),
    (
        "markdown",
        "markdown $post.body",
        "Text with **bold**, # titles, - lists and [links](/), safe for what visitors write.",
    ),
    (
        "children",
        "children",
        "Inside your own function: whatever was put in its `{ ... }`.",
    ),
];

/// What the named settings of elements are for, as in `link "Home", to: "/"`.
pub const OPTION_DOCS: &[(&str, &str)] = &[
    ("to", "the address it goes to"),
    ("tone", "success, danger, warning or ghost"),
    ("alt", "what the picture shows"),
    ("id", "a name, for links like \"#menu\""),
    ("subtitle", "smaller words below"),
    ("value", "what it starts with"),
    ("open", "true to start open"),
    ("max", "how much a full bar is"),
    ("label", "the words next to it"),
    ("type", "what kind"),
    ("placeholder", "a hint inside the empty box"),
    ("required", "true if it can't be empty"),
    ("options", "what there is to pick from"),
    ("show", "which columns"),
    ("record", "what to edit"),
    ("method", "\"get\" for a search"),
    ("title", "the words above it"),
    ("x", "what names each one"),
    ("y", "the number, or a list of them"),
    ("count", "count how many there are of each"),
    ("unit", "\"$\", \"%\" or a word after the number"),
    ("description", "a sentence for search results"),
    ("image", "a picture for shared links"),
];

pub const BUILTIN_DOCS: &[Doc] = &[
    ("print", "print \"Hi\", $name", "Write to the terminal."),
    (
        "debug",
        "debug $thing",
        "Show a value in the terminal and on the page, then carry on with it.",
    ),
    (
        "ask",
        "$name = ask(\"Your name?\")",
        "Ask a question in the terminal.",
    ),
    ("wait", "wait 2", "Pause for this many seconds."),
    ("len", "len($list)", "How many things, or how many letters."),
    ("upper", "$text.upper()", "ALL CAPITALS."),
    ("lower", "$text.lower()", "all small letters."),
    ("capitalize", "$text.capitalize()", "First letter big."),
    ("title_case", "$text.title_case()", "Every Word Big."),
    ("trim", "$text.trim()", "Without the spaces at either end."),
    ("split", "$text.split(\",\")", "Cut text into a list."),
    ("join", "$list.join(\", \")", "Glue a list into text."),
    ("words", "$text.words()", "A list of the words."),
    ("lines", "$text.lines()", "A list of the lines."),
    (
        "repeat",
        "\"ab\".repeat(3)",
        "The same text again and again. `repeat 3 { ... }` repeats code.",
    ),
    (
        "contains",
        "$text.contains(\"hi\")",
        "Whether it's in there. `\"hi\" in $text` works too.",
    ),
    (
        "replace",
        "$text.replace(\"a\", \"b\")",
        "Swap every match.",
    ),
    (
        "starts_with",
        "$text.starts_with(\"a\")",
        "Whether it begins this way.",
    ),
    (
        "ends_with",
        "$text.ends_with(\"z\")",
        "Whether it ends this way.",
    ),
    (
        "slice",
        "$list.slice(1, 3)",
        "From one position up to another.",
    ),
    (
        "truncate",
        "$text.truncate(100)",
        "Cut long text short, with …",
    ),
    (
        "slug",
        "slug(\"Hello, World!\")",
        "Text for an address: hello-world.",
    ),
    ("str", "str(5)", "Anything as text."),
    (
        "num",
        "num(\"5\")",
        "Text as a number, or null if it isn't one.",
    ),
    ("int", "int(5.7)", "A whole number."),
    (
        "round",
        "round(3.14159, 2)",
        "Round, to this many decimals.",
    ),
    ("floor", "floor(2.9)", "Round down."),
    ("ceil", "ceil(2.1)", "Round up."),
    ("abs", "abs(-3)", "Without the minus sign."),
    ("sqrt", "sqrt(16)", "Square root."),
    ("pow", "pow(2, 8)", "One number to the power of another."),
    (
        "clamp",
        "$n.clamp(0, 10)",
        "Keep a number between two others.",
    ),
    (
        "min",
        "min(3, 7)",
        "The smallest. `$list.min(.price)` works too.",
    ),
    (
        "max",
        "max(3, 7)",
        "The biggest. `$list.max(.price)` works too.",
    ),
    ("sum", "$cart.sum(.price)", "Add everything up."),
    ("avg", "$cart.avg(.price)", "The average."),
    (
        "percent",
        "percent(1, 4)",
        "One number out of another: 25%.",
    ),
    (
        "money",
        "money(1234.5)",
        "$1,234.50. Add \"€\" for another currency.",
    ),
    ("plural", "plural(3, \"story\")", "3 stories."),
    (
        "range",
        "range(5)",
        "0, 1, 2, 3, 4. `1..5` counts from 1 to 5.",
    ),
    ("keys", "$record.keys()", "The names in a record."),
    ("values", "$record.values()", "The values in a record."),
    (
        "has",
        "$record.has(\"name\")",
        "Whether a record has a value there.",
    ),
    (
        "merge",
        "merge($a, $b)",
        "Two records as one. The second wins. `{ ...$a, b: 1 }` works too.",
    ),
    ("push", "$list.push(4)", "Add to the end."),
    ("pop", "$list.pop()", "Take the last one off."),
    ("insert", "$list.insert(0, \"first\")", "Add at a position."),
    (
        "remove",
        "$list.remove(\"b\")",
        "Take out everything equal to this. On a record, take out a name.",
    ),
    ("first", "$list.first()", "The first one."),
    ("last", "$list.last()", "The last one."),
    ("take", "$list.take(3)", "Just the first few."),
    ("skip", "$list.skip(3)", "Everything after the first few."),
    ("chunk", "$list.chunk(3)", "Groups of this many."),
    ("zip", "$names.zip($ages)", "Pair up two lists."),
    (
        "flatten",
        "$lists.flatten()",
        "A list of lists as one list.",
    ),
    (
        "compact",
        "$list.compact()",
        "Without nulls and empty text.",
    ),
    ("unique", "$list.unique()", "Without repeats."),
    (
        "reverse",
        "$list.reverse()",
        "Back to front. Text can do it too.",
    ),
    ("shuffle", "$list.shuffle()", "In a random order."),
    (
        "sort",
        "$list.sort(.price, \"desc\")",
        "In order. Say what to sort by, and \"desc\" for biggest first.",
    ),
    (
        "sort_by",
        "$list.sort_by(\"price\")",
        "In order of a field.",
    ),
    (
        "map",
        "$list.map(.name)",
        "Turn each one into something else. `$list.map($x => $x * 2)`.",
    ),
    (
        "filter",
        "$list.filter(.done)",
        "Keep the ones where this is true.",
    ),
    (
        "reject",
        "$list.reject(.done)",
        "Drop the ones where this is true.",
    ),
    (
        "find",
        "$list.find(.name == \"Ada\")",
        "The first one where this is true.",
    ),
    (
        "find_index",
        "$list.find_index(.done)",
        "The position of the first one where this is true.",
    ),
    (
        "index_of",
        "$list.index_of(\"b\")",
        "The position of a value.",
    ),
    ("count", "$list.count(.done)", "How many are true."),
    ("any", "$list.any(.done)", "Whether at least one is true."),
    ("all", "$list.all(.done)", "Whether every one is true."),
    (
        "each",
        "$list.each($x => print($x))",
        "Do something with each one.",
    ),
    (
        "reduce",
        "$list.reduce(0, ($sum, $x) => $sum + $x)",
        "Boil a list down to one value.",
    ),
    (
        "group_by",
        "$list.group_by(.kind)",
        "A record of lists, one for each kind.",
    ),
    ("min_by", "$list.min_by(.age)", "The one with the smallest."),
    ("max_by", "$list.max_by(.age)", "The one with the biggest."),
    ("type", "type($x)", "What kind of value this is, as text."),
    (
        "json",
        "json($data)",
        "In a route: answer with JSON. Elsewhere: the value as JSON text.",
    ),
    ("parse_json", "parse_json($text)", "JSON text as values."),
    ("now", "now()", "The time, in seconds."),
    (
        "date",
        "date($post.created_at, \"%B %e, %Y\")",
        "A time as text.",
    ),
    ("ago", "ago($post.created_at)", "3 hours ago."),
    (
        "random",
        "random(1, 6)",
        "A random whole number between two others.",
    ),
    ("pick", "$list.pick()", "A random one from a list."),
    ("token", "token()", "A long secret that nobody can guess."),
    ("env", "env(\"API_KEY\")", "A setting from outside the app."),
    ("read_file", "read_file(\"notes.txt\")", "What's in a file."),
    (
        "write_file",
        "write_file(\"notes.txt\", $text)",
        "Save text to a file.",
    ),
    (
        "file_exists",
        "file_exists(\"notes.txt\")",
        "Whether there's a file here.",
    ),
    (
        "app",
        "app { name: \"My app\" }",
        "Your app's name. Also color, footer, and nav: false to hide the top bar.",
    ),
    (
        "nav",
        "nav \"Posts\", \"/posts\"",
        "Add a link to the top bar.",
    ),
    (
        "auth",
        "auth",
        "Turn on accounts: /signup, /login, /logout and a User model.",
    ),
    (
        "current_user",
        "current_user()",
        "Who's logged in, or null.",
    ),
    ("logged_in", "logged_in()", "Whether someone is logged in."),
    (
        "require_login",
        "require_login()",
        "Send people to log in before they see this page.",
    ),
    (
        "redirect",
        "redirect \"/posts\", \"Saved.\"",
        "Go to another page, with a message to show there.",
    ),
    (
        "flash",
        "flash \"Saved.\"",
        "A message at the top of the next page.",
    ),
    (
        "status",
        "status 422",
        "The HTTP status code to answer with.",
    ),
    (
        "not_found",
        "not_found()",
        "Stop, and show the \"page not found\" page.",
    ),
    (
        "params",
        "$params.name",
        "Everything sent with the request.",
    ),
    (
        "save_upload",
        "save_upload($files.photo)",
        "Keep an uploaded file, and get its address.",
    ),
    (
        "visit",
        "visit(\"/\")",
        "In a test: open a page. Has status, text, title, path and json.",
    ),
    (
        "send",
        "send \"/posts\", { title: \"Hi\" }",
        "In a test: send a form, and get the page it leads to.",
    ),
    (
        "log_in",
        "log_in($user)",
        "In a test: be this person from now on.",
    ),
    (
        "IO_PrintLineEx",
        "IO_PrintLineEx(\"Hi\")",
        "`print`, for people who miss the enterprise.",
    ),
    (
        "str_len",
        "str_len($text)",
        "`len`, for people who miss the enterprise.",
    ),
    (
        "arrayLength",
        "arrayLength($list)",
        "`len`, for people who miss the enterprise.",
    ),
    (
        "str_char_at",
        "str_char_at($text, 0)",
        "One letter. `$text[0]` is shorter.",
    ),
];

pub const WORD_DOCS: &[Doc] = &[
    (
        "if",
        "if $a > 1 { ... } else { ... }",
        "Do this, or else that.",
    ),
    ("else", "else { ... }", "When the `if` wasn't true."),
    ("unless", "unless $done { ... }", "`if not`."),
    (
        "for",
        "for $item in $list { ... }",
        "Once for each thing. `for $i, $item in $list` counts too, from 0.",
    ),
    (
        "while",
        "while $n < 10 { ... }",
        "Again and again, as long as this is true.",
    ),
    ("repeat", "repeat 3 { ... }", "This many times."),
    (
        "match",
        "match $x { 1 => \"one\", 2..9 => \"a few\", else => \"many\" }",
        "Pick the first choice that fits.",
    ),
    (
        "fn",
        "fn greet($name = \"you\") { \"Hi {$name}\" }",
        "Make a function. The last line is what it gives back.",
    ),
    ("return", "return $x", "Stop here and give this back."),
    ("break", "break", "Leave the loop."),
    ("continue", "continue", "On to the next one."),
    ("and", "$a and $b", "Both."),
    ("or", "$a or $b", "Either one."),
    ("not", "not $a", "The opposite."),
    (
        "in",
        "\"a\" in $list",
        "Whether it's in a list, a record or some text.",
    ),
    ("true", "true", "Yes."),
    ("false", "false", "No."),
    (
        "null",
        "null",
        "Nothing. `$x ?? \"default\"` fills in for it, and `$x?.name` is safe with it.",
    ),
    (
        "model",
        "model Post { title: text required, likes: number = 0 }",
        "Something to save. Gives you Post.create, .all, .find, .where and more.",
    ),
    (
        "resource",
        "resource Post",
        "Pages to list, show, add, edit and delete a model.",
    ),
    (
        "style",
        "style card { padding: 24, hover { lift: 4 } }",
        "How something looks. `style card.fancy` is used as `card.fancy { ... }`.",
    ),
    (
        "theme",
        "theme midnight",
        "The look of the whole app. `theme { color: green }` changes one thing.",
    ),
    (
        "animation",
        "animation hop { 50% { move: 0 -10 } }",
        "Make a movement, used as `animate: hop`.",
    ),
    (
        "test",
        "test \"it works\" { expect visit(\"/\").status == 200 }",
        "Check your app with `rebecca test`.",
    ),
    (
        "expect",
        "expect $a == 1",
        "In a test: this has to be true.",
    ),
    (
        "every",
        "every 10 minutes { ... }",
        "Do this again and again while the app runs. Also `every day at \"9:00\"`, in UTC.",
    ),
    (
        "import",
        "import \"helpers.rebecca\"",
        "Use another file. Files next to app.rebecca are included already.",
    ),
    (
        "try",
        "try { ... } catch $problem { ... }",
        "If something goes wrong, do this instead.",
    ),
    (
        "catch",
        "catch $problem { ... }",
        "What to do when `try` fails.",
    ),
    ("throw", "throw \"Too many\"", "Stop with an error."),
    (
        "get",
        "get \"/posts/:id\" { ... }",
        "What to show at an address. `:id` becomes `$id`.",
    ),
    (
        "post",
        "post \"/posts\" { ... }",
        "What to do with a form. Its fields are in `$form`.",
    ),
    ("put", "put \"/posts/:id\" { ... }", "Answer a PUT request."),
    (
        "patch",
        "patch \"/posts/:id\" { ... }",
        "Answer a PATCH request.",
    ),
    (
        "delete",
        "delete \"/posts/:id\" { ... }",
        "Answer a DELETE request.",
    ),
];

pub const MODEL_DOCS: &[Doc] = &[
    ("all", "Post.all()", "Every one."),
    ("latest", "Post.latest(10)", "Newest first."),
    ("count", "Post.count()", "How many there are."),
    ("first", "Post.first()", "The oldest."),
    ("last", "Post.last()", "The newest."),
    ("find", "Post.find($id)", "The one with this id, or null."),
    (
        "find_by",
        "Post.find_by(\"slug\", $slug)",
        "The first one with this value.",
    ),
    (
        "find_or_create",
        "Tag.find_or_create({ name: \"new\" })",
        "The one like this, made if it's missing.",
    ),
    (
        "where",
        "Post.where({ live: true })",
        "The ones that match. `Post.where(.likes > 5)` works too.",
    ),
    (
        "search",
        "Post.search(\"title\", $query.q)",
        "The ones with this text in a field.",
    ),
    (
        "order_by",
        "Post.order_by(\"likes\", \"desc\")",
        "All of them, in order.",
    ),
    (
        "paginate",
        "Post.paginate($query.page, 10)",
        "One page of them, as `.items`. Goes with `pagination`.",
    ),
    (
        "create",
        "Post.create title: \"Hi\"",
        "Save a new one. Check `.errors` on what comes back.",
    ),
    (
        "update",
        "$post.update title: \"Hi\"",
        "Change a saved one.",
    ),
    (
        "save",
        "$post.save()",
        "Save the changes you made to its fields.",
    ),
    ("delete", "$post.delete()", "Remove it for good."),
    ("reload", "$post.reload()", "Get its newest version."),
    ("fields", "Post.fields()", "The names of its fields."),
];

/// Things that aren't words of their own anywhere else.
const MORE_DOCS: &[Doc] = &[
    ("gradient", "background: gradient(pink, orange)", "One color turning into another. Start with an angle if you like: gradient(90, pink, orange)."),
    ("colors", "theme { colors { brand: #ff3366 } }", "Name your own colors, then use them anywhere: brand, brand.light."),
    ("css", "css { mix-blend-mode: multiply }", "Plain CSS, for the rare thing Rebecca has no word for."),
    ("look", "style card { padding: 24 }", "Looks are made with `style` and `theme`. Run `rebecca styles` to see everything."),
];

fn look_up(table: &[Doc], name: &str) -> Option<Doc> {
    table.iter().find(|(n, _, _)| *n == name).copied()
}

/// Every name there's help for.
pub fn names() -> Vec<&'static str> {
    [ELEMENT_DOCS, BUILTIN_DOCS, WORD_DOCS, MODEL_DOCS]
        .iter()
        .flat_map(|t| t.iter().map(|d| d.0))
        .chain(
            props::GROUPS
                .iter()
                .flat_map(|g| g.1.iter().map(|p| p.name)),
        )
        .chain(STATES.iter().chain(LOOKS).map(|s| s.0))
        .collect()
}

/// The entries for a name, as (how to write it, what it does).
pub fn about(name: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        [ELEMENT_DOCS, BUILTIN_DOCS, WORD_DOCS, MODEL_DOCS, MORE_DOCS]
            .iter()
            .filter_map(|t| look_up(t, name))
            .map(|(_, usage, about)| (usage.into(), about.into()))
            .collect();
    out.extend(about_style(name));
    out
}

/// The same, for the words that go inside `style` and `theme`.
pub fn about_style(name: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(p) = props::find(name) {
        let first = p.example.split(" · ").next().unwrap_or("");
        let usage = if first.is_empty() {
            p.name.to_string()
        } else {
            format!("{}: {first}", p.name)
        };
        let about = match (p.about, p.example.contains(" · ")) {
            ("", true) => format!("Try {}.", p.example),
            (about, true) => format!("{}. Try {}.", sentence(about), p.example),
            (about, false) => format!("{}.", sentence(about)),
        };
        out.push((usage, about));
    }
    let tables = [(STATES, "{ ... }"), (LOOKS, "")];
    for (table, after) in tables {
        if let Some((n, about)) = table.iter().find(|(n, _)| *n == name) {
            let usage = if after.is_empty() {
                format!("card.{n}")
            } else {
                format!("{n} {after}")
            };
            out.push((usage, format!("{}.", sentence(about))));
        }
    }
    for (n, _, about) in theme::COLORS.iter().chain(theme::KNOBS) {
        if *n == name && props::find(name).is_none() {
            let about = format!("{}.", sentence(about));
            out.push((format!("theme {{ {n}: ... }}"), about));
        }
    }
    if let Some(p) = theme::preset(name) {
        out.push((format!("theme {name}"), format!("{}.", sentence(p.about))));
    }
    out
}

/// The tables keep short phrases. On their own they read better with a capital letter.
fn sentence(phrase: &str) -> String {
    let phrase = phrase.trim_end_matches('.');
    let mut chars = phrase.chars();
    chars
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(chars).collect())
}

/// Whether `name` is an element with a `style`.
pub fn is_element(name: &str) -> bool {
    ELEMENTS.iter().any(|(n, _, _)| *n == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chill::interp::{BUILTINS, UI_BUILTINS};
    use crate::chill::lexer::{KEYWORDS, SOFT_KEYWORDS};
    use crate::chill::parser::{parse, FIELD_TYPES};

    #[test]
    fn everything_is_documented() {
        let has = |t: &[Doc], n: &str| look_up(t, n).is_some();
        for n in UI_BUILTINS {
            assert!(has(ELEMENT_DOCS, n), "element {n}");
        }
        for n in BUILTINS {
            assert!(has(BUILTIN_DOCS, n), "built-in {n}");
        }
        for n in KEYWORDS.iter().chain(SOFT_KEYWORDS) {
            assert!(has(WORD_DOCS, n), "keyword {n}");
        }
        for (n, _, _) in ELEMENT_DOCS {
            assert!(
                UI_BUILTINS.contains(n),
                "{n} is documented but doesn't exist"
            );
        }
        for (n, _, _) in BUILTIN_DOCS {
            assert!(BUILTINS.contains(n), "{n} is documented but doesn't exist");
        }
    }

    #[test]
    fn every_example_parses() {
        // `else` and `catch` only make sense after something else.
        let words = WORD_DOCS
            .iter()
            .filter(|(n, _, _)| !["else", "catch"].contains(n));
        for (n, usage, _) in [ELEMENT_DOCS, BUILTIN_DOCS, MODEL_DOCS]
            .iter()
            .flat_map(|t| t.iter())
            .chain(words)
        {
            let parsed = parse(&usage.replace("...", ""));
            assert!(
                parsed.errors.is_empty(),
                "{n}: {usage}: {:?}",
                parsed.errors
            );
        }
    }

    /// The examples in the guide: blocks with six spaces in front, without the commands, keys and
    /// error messages that look the same.
    fn guide_examples() -> Vec<String> {
        let guide = include_str!("../../../../docs/.chill/GUIDE.md");
        let mut blocks = vec![String::new()];
        for line in guide.lines() {
            match line.strip_prefix("      ") {
                Some(code) => {
                    let last = blocks.last_mut().unwrap();
                    last.push_str(code);
                    last.push('\n');
                }
                None if line.trim().is_empty() => blocks.last_mut().unwrap().push('\n'),
                None => blocks.push(String::new()),
            }
        }
        let not_code = ["rebecca ", "./", "error ", "Tab ", "len ", "clamp", "  "];
        blocks.retain(|b| {
            let b = b.trim_start_matches('\n');
            !b.trim().is_empty() && !not_code.iter().any(|n| b.starts_with(n))
        });
        blocks
    }

    #[test]
    fn the_guide_is_right() {
        let examples = guide_examples();
        assert!(examples.len() > 20, "{}", examples.len());
        for code in &examples {
            let parsed = parse(code);
            assert!(parsed.errors.is_empty(), "{:?}\n{code}", parsed.errors);
        }
    }

    #[test]
    fn settings_are_documented() {
        for (element, options) in crate::chill::interp::OPTIONS {
            for (name, _) in *options {
                let known = OPTION_DOCS.iter().any(|(n, _)| n == name);
                assert!(known || matches!(*name, "href" | "src"), "{element} {name}");
            }
        }
    }

    #[test]
    fn the_guide_lists_everything() {
        let guide = include_str!("../../../../docs/.chill/GUIDE.md");
        let words: Vec<&str> = guide
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .collect();
        let left_out = [
            // Said another way, or only for old times' sake.
            "sort_by",
            "range",
            "params",
            "str_char_at",
        ];
        for n in UI_BUILTINS.iter().chain(BUILTINS) {
            assert!(
                words.contains(n) || left_out.contains(n),
                "{n} isn't in the guide"
            );
        }
        for p in theme::PRESETS {
            assert!(
                words.contains(&p.name),
                "theme {} isn't in the guide",
                p.name
            );
        }
        for (n, _) in STATES.iter().chain(LOOKS) {
            assert!(words.contains(n), "{n} isn't in the guide");
        }
    }

    #[test]
    fn vs_code_colors_every_word() {
        let grammar = include_str!("../../../../editors/vscode/syntaxes/rebecca.tmLanguage.json");
        let words: Vec<&str> = grammar
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .collect();
        let states = STATES.iter().map(|(n, _)| n);
        let all = UI_BUILTINS.iter().chain(BUILTINS).chain(KEYWORDS);
        for n in all.chain(SOFT_KEYWORDS).chain(FIELD_TYPES).chain(states) {
            assert!(words.contains(n), "{n} isn't in the VS Code grammar");
        }
    }
}

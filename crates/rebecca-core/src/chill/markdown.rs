//! `markdown $text`: writing with `**bold**`, `# titles` and `- lists`, as page HTML. Everything is
//! escaped and links are checked, so it's safe for text that visitors wrote.

use super::ui::{escape, safe_url};

/// Quotes and lists inside each other stop nesting here, however many `>` someone types.
const DEEPEST: usize = 8;

pub fn html(text: &str) -> String {
    let text = text.replace('\t', "    ");
    let lines: Vec<&str> = text.lines().collect();
    let mut out = String::with_capacity(text.len() * 2);
    blocks(&dedent(&lines), 0, false, &mut out);
    out
}

/// Take away the indentation that every line shares.
fn dedent<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let shared = lines
        .iter()
        .filter(|l| !l.trim().is_empty())
        .map(|l| indent(l))
        .min()
        .unwrap_or(0);
    lines.iter().map(|l| cut(l, shared)).collect()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// A line without its first `n` spaces, or as many as it has.
fn cut(line: &str, n: usize) -> &str {
    &line[indent(line).min(n)..]
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|b| *b == b'#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && rest.starts_with(' '))
        .then(|| (level, rest.trim().trim_end_matches('#').trim_end()))
}

fn is_rule(line: &str) -> bool {
    let marks: String = line.chars().filter(|c| *c != ' ').collect();
    marks.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|m| marks.replace(m, "").is_empty())
}

/// The start of a list item: whether it's numbered, its number, and how far in its words are.
fn bullet(line: &str) -> Option<(bool, u32, usize)> {
    let start = indent(line);
    let rest = &line[start..];
    if ["- ", "* ", "+ "].iter().any(|b| rest.starts_with(b)) && !is_rule(line) {
        return Some((false, 0, start + 2));
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = &rest[digits..];
    if (1..=6).contains(&digits) && (after.starts_with(". ") || after.starts_with(") ")) {
        return Some((true, rest[..digits].parse().ok()?, start + digits + 2));
    }
    None
}

fn is_table_line(line: &str) -> bool {
    let line = line.trim();
    line.contains('-') && line.contains('|') && line.chars().all(|c| "|-: ".contains(c))
}

fn cells(line: &str) -> Vec<&str> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|').map(str::trim).collect()
}

/// `tight` is for list items without blank lines between them, which aren't paragraphs.
fn blocks(lines: &[&str], depth: usize, tight: bool, out: &mut String) {
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let bare = line.trim();
        if bare.is_empty() {
            i += 1;
            continue;
        }
        if let Some(fence) = ["```", "~~~"].iter().find(|f| bare.starts_with(**f)) {
            let inside = indent(line);
            i += 1;
            out.push_str("<pre><code>");
            while i < lines.len() && !lines[i].trim().starts_with(fence) {
                out.push_str(&escape(cut(lines[i], inside)));
                out.push('\n');
                i += 1;
            }
            out.push_str("</code></pre>");
            i += 1;
            continue;
        }
        if let Some((level, title)) = heading(bare) {
            // The page already has its one big title.
            let tag = format!("h{}", (level + 1).min(4));
            out.push_str(&format!("<{tag}>"));
            inline(title, 0, out);
            out.push_str(&format!("</{tag}>"));
            i += 1;
            continue;
        }
        if is_rule(bare) {
            out.push_str("<hr>");
            i += 1;
            continue;
        }
        if bare.starts_with('>') && depth < DEEPEST {
            let mut inside = Vec::new();
            while i < lines.len() && !lines[i].trim().is_empty() {
                let l = lines[i].trim_start();
                let l = l.strip_prefix('>').unwrap_or(l);
                inside.push(l.strip_prefix(' ').unwrap_or(l));
                i += 1;
            }
            out.push_str("<blockquote>");
            blocks(&inside, depth + 1, false, out);
            out.push_str("</blockquote>");
            continue;
        }
        if let Some((numbered, first, _)) = bullet(line).filter(|_| depth < DEEPEST) {
            i = list(lines, i, numbered, first, depth, out);
            continue;
        }
        if bare.contains('|') && lines.get(i + 1).is_some_and(|l| is_table_line(l)) {
            let head = cells(bare);
            out.push_str("<div class=\"table-wrap\"><table><tr>");
            for c in &head {
                out.push_str("<th>");
                inline(c, 0, out);
                out.push_str("</th>");
            }
            out.push_str("</tr>");
            i += 2;
            while i < lines.len() && lines[i].contains('|') {
                let row = cells(lines[i]);
                out.push_str("<tr>");
                for n in 0..head.len() {
                    out.push_str("<td>");
                    inline(row.get(n).unwrap_or(&""), 0, out);
                    out.push_str("</td>");
                }
                out.push_str("</tr>");
                i += 1;
            }
            out.push_str("</table></div>");
            continue;
        }
        // A paragraph goes on until a blank line or the start of something else.
        let start = i;
        i += 1;
        while i < lines.len() {
            let l = lines[i].trim();
            let ends = l.is_empty()
                || l.starts_with("```")
                || l.starts_with("~~~")
                || l.starts_with('>')
                || heading(l).is_some()
                || is_rule(l)
                || bullet(lines[i]).is_some();
            if ends {
                break;
            }
            i += 1;
        }
        let mut text = String::new();
        for (n, l) in lines[start..i].iter().enumerate() {
            if n > 0 {
                text.push('\n');
            }
            // Two spaces or a backslash at the end start a new line.
            if l.ends_with("  ") && start + n + 1 < i {
                text.push_str(l.trim());
                text.push('\\');
            } else {
                text.push_str(l.trim());
            }
        }
        if !tight {
            out.push_str("<p>");
        }
        inline(&text, 0, out);
        if !tight {
            out.push_str("</p>");
        }
    }
}

/// A list starting at line `i`. Returns the line after it.
fn list(
    lines: &[&str],
    mut i: usize,
    numbered: bool,
    first: u32,
    depth: usize,
    out: &mut String,
) -> usize {
    let base = indent(lines[i]);
    let mut items: Vec<Vec<&str>> = Vec::new();
    let mut loose = false;
    while i < lines.len() {
        let line = lines[i];
        let Some((n, _, words)) = bullet(line).filter(|_| indent(line) <= base + 1) else {
            break;
        };
        if n != numbered {
            break;
        }
        let mut item = vec![line.get(words..).unwrap_or("")];
        i += 1;
        while i < lines.len() {
            let l = lines[i];
            if l.trim().is_empty() {
                // A blank line belongs to the item if what comes next is still inside it.
                let next = lines[i..].iter().find(|l| !l.trim().is_empty());
                match next {
                    Some(n) if indent(n) >= base + 2 => {
                        loose = true;
                        item.push("");
                    }
                    Some(n) if bullet(n).is_some_and(|(k, _, _)| k == numbered) => loose = true,
                    _ => break,
                }
                i += 1;
                continue;
            }
            if indent(l) <= base + 1 && bullet(l).is_some() {
                break;
            }
            if indent(l) < base + 2 && lines[i - 1].trim().is_empty() {
                break;
            }
            item.push(cut(l, words));
            i += 1;
        }
        items.push(item);
        if i < lines.len() && lines[i].trim().is_empty() {
            break;
        }
    }
    let tag = if numbered { "ol" } else { "ul" };
    let start = if numbered && first != 1 {
        format!(" start=\"{first}\"")
    } else {
        String::new()
    };
    out.push_str(&format!("<{tag} class=\"list\"{start}>"));
    for item in &items {
        out.push_str("<li>");
        blocks(item, depth + 1, !loose, out);
        out.push_str("</li>");
    }
    out.push_str(&format!("</{tag}>"));
    i
}

/// Marks that go around words, longest first, and what they mean.
const AROUND: &[(&str, &str)] = &[
    ("**", "strong"),
    ("__", "strong"),
    ("~~", "s"),
    ("*", "em"),
    ("_", "em"),
];

fn inline(text: &str, depth: usize, out: &mut String) {
    // Marks known to have no partner later on, so long text full of them stays quick to read.
    let mut alone = [false; AROUND.len()];
    let mut links_end = Some(0);
    let mut plain = 0;
    let mut i = 0;
    while let Some(c) = text[i..].chars().next() {
        let rest = &text[i..];
        let before = text[..i].chars().next_back();
        let flush = |out: &mut String| out.push_str(&escape(&text[plain..i]));
        let mut used = 0;
        match c {
            '\\' => {
                let next = rest[1..].chars().next();
                if next == Some('\n') {
                    flush(out);
                    out.push_str("<br>");
                    used = 2;
                } else if let Some(n) = next.filter(char::is_ascii_punctuation) {
                    flush(out);
                    out.push_str(&escape(&n.to_string()));
                    used = 2;
                }
            }
            '`' => {
                let ticks = rest.bytes().take_while(|b| *b == b'`').count();
                match closing_ticks(&rest[ticks..], ticks) {
                    Some(end) => {
                        flush(out);
                        let code = rest[ticks..ticks + end].trim();
                        out.push_str(&format!("<code>{}</code>", escape(code)));
                        used = ticks * 2 + end;
                    }
                    // Step over all of them, so the next one doesn't look again.
                    None => {
                        i += ticks;
                        continue;
                    }
                }
            }
            '*' | '_' | '~' => {
                let found = AROUND
                    .iter()
                    .enumerate()
                    .find(|(_, (m, _))| rest.starts_with(m));
                if let Some((which, (mark, tag))) = found {
                    let word = before.is_some_and(char::is_alphanumeric);
                    let opens = rest[mark.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| !c.is_whitespace())
                        // snake_case_names stay as they are.
                        && !(c == '_' && word);
                    if opens && !alone[which] && depth < DEEPEST {
                        match partner(&rest[mark.len()..], mark) {
                            Some(end) => {
                                flush(out);
                                out.push_str(&format!("<{tag}>"));
                                inline(&rest[mark.len()..mark.len() + end], depth + 1, out);
                                out.push_str(&format!("</{tag}>"));
                                used = mark.len() * 2 + end;
                            }
                            None => alone[which] = true,
                        }
                    }
                    if used == 0 {
                        i += mark.len();
                        continue;
                    }
                }
            }
            '[' | '!' => {
                let picture = rest.starts_with("![");
                let open = i + usize::from(picture);
                if text[open..].starts_with('[') {
                    if links_end.is_some_and(|end| end <= open) {
                        links_end = text[open..].find("](").map(|n| open + n);
                    }
                    let inside = links_end.map(|end| &text[open + 1..end]);
                    if let Some(words) = inside.filter(|w| !w.contains('[')) {
                        let after = &text[open + words.len() + 3..];
                        if let Some((to, length)) = address(after) {
                            flush(out);
                            if picture {
                                out.push_str(&format!(
                                    "<img src=\"{}\" alt=\"{}\" loading=\"lazy\">",
                                    safe_url(to),
                                    escape(words)
                                ));
                            } else {
                                out.push_str(&format!("<a href=\"{}\">", safe_url(to)));
                                inline(words, DEEPEST.max(depth + 1), out);
                                out.push_str("</a>");
                            }
                            used = open - i + words.len() + 3 + length;
                        }
                    }
                }
            }
            // An address on its own is a link, unless this is already inside one.
            'h' if depth < DEEPEST
                && !before.is_some_and(char::is_alphanumeric)
                && (rest.starts_with("https://") || rest.starts_with("http://")) =>
            {
                let end = rest
                    .find(|c: char| c.is_whitespace() || "<>\"".contains(c))
                    .unwrap_or(rest.len());
                let to =
                    rest[..end].trim_end_matches(['.', ',', ')', '!', '?', ':', ';', '*', '_']);
                if to.len() > "https://".len() {
                    flush(out);
                    out.push_str(&format!("<a href=\"{}\">{}</a>", safe_url(to), escape(to)));
                    used = to.len();
                }
            }
            _ => {}
        }
        if used == 0 {
            i += c.len_utf8();
        } else {
            i += used;
            plain = i;
        }
    }
    out.push_str(&escape(&text[plain..]));
}

/// Where the run of exactly `n` backticks that closes some code starts.
fn closing_ticks(text: &str, n: usize) -> Option<usize> {
    let mut i = 0;
    while let Some(at) = text[i..].find('`') {
        let start = i + at;
        let run = text[start..].bytes().take_while(|b| *b == b'`').count();
        if run == n {
            return Some(start);
        }
        i = start + run;
    }
    None
}

/// Where the mark that closes `mark` starts: right after a word, and not part of a longer one.
fn partner(text: &str, mark: &str) -> Option<usize> {
    let c = mark.chars().next()?;
    let mut i = 0;
    while let Some(at) = text[i..].find(c) {
        let start = i + at;
        let run = text[start..].chars().take_while(|x| *x == c).count();
        let word_before = text[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !c.is_whitespace());
        let word_after = text[start + run..]
            .chars()
            .next()
            .is_some_and(char::is_alphanumeric);
        let closes = run == mark.len() || run >= 3;
        if closes && word_before && !(c == '_' && word_after) {
            // `***` closes the inside one first, and this one with what's left.
            return Some(start + run - mark.len());
        }
        i = start + run;
    }
    None
}

/// The address in `(address "title")` after its first bracket, and how long all of it is.
fn address(text: &str) -> Option<(&str, usize)> {
    let mut open = 0;
    // No real address is longer, and looking further would make many unfinished ones slow.
    for (i, c) in text.char_indices().take(1000) {
        match c {
            '\n' => return None,
            '(' => open += 1,
            ')' if open > 0 => open -= 1,
            ')' => {
                let to = text[..i].split_whitespace().next().unwrap_or("");
                return Some((to, i + 1));
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_can_be_bold_italic_code_and_links() {
        for (text, want) in [
            (
                "**bold** and *soft*",
                "<strong>bold</strong> and <em>soft</em>",
            ),
            ("***both***", "<strong><em>both</em></strong>"),
            ("a **b *c* d** e", "a <strong>b <em>c</em> d</strong> e"),
            ("__a__ ~~b~~ _c_", "<strong>a</strong> <s>b</s> <em>c</em>"),
            ("snake_case_name", "snake_case_name"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("**never closed", "**never closed"),
            (
                "`a **b**` ``c ` d``",
                "<code>a **b**</code> <code>c ` d</code>",
            ),
            ("\\*not\\*", "*not*"),
            ("[Home](/) now", "<a href=\"/\">Home</a> now"),
            ("[a [b](/c)", "[a <a href=\"/c\">b</a>"),
            ("[x](javascript:alert)", "<a href=\"#\">x</a>"),
            ("[x](/a_(b))", "<a href=\"/a_(b)\">x</a>"),
            (
                "![A cat](/c.jpg)",
                "<img src=\"/c.jpg\" alt=\"A cat\" loading=\"lazy\">",
            ),
            (
                "See https://a.co/b.",
                "See <a href=\"https://a.co/b\">https://a.co/b</a>.",
            ),
            ("[https://a.co](/x)", "<a href=\"/x\">https://a.co</a>"),
            ("<b>&", "&lt;b&gt;&amp;"),
            ("one  \ntwo", "one<br>two"),
            ("é*ü*é [", "é<em>ü</em>é ["),
        ] {
            assert_eq!(html(text), format!("<p>{want}</p>"), "{text}");
        }
    }

    #[test]
    fn blocks_become_titles_lists_quotes_tables_and_code() {
        for (text, want) in [
            ("# Hi\ntext", "<h2>Hi</h2><p>text</p>"),
            ("#hashtag", "<p>#hashtag</p>"),
            ("a\nb\n\nc", "<p>a\nb</p><p>c</p>"),
            (
                "- a\n- b\n  - c\n- d",
                "<ul class=\"list\"><li>a</li><li>b<ul class=\"list\"><li>c</li></ul></li><li>d</li></ul>",
            ),
            (
                "3. a\n4. b\n\nend",
                "<ol class=\"list\" start=\"3\"><li>a</li><li>b</li></ol><p>end</p>",
            ),
            (
                "- a\n\n- b",
                "<ul class=\"list\"><li><p>a</p></li><li><p>b</p></li></ul>",
            ),
            ("> a\n> b", "<blockquote><p>a\nb</p></blockquote>"),
            ("a\n\n---\n\nb", "<p>a</p><hr><p>b</p>"),
            (
                "```js\n<a>\n  b\n```\nc",
                "<pre><code>&lt;a&gt;\n  b\n</code></pre><p>c</p>",
            ),
            (
                "| a | b |\n|---|:-:|\n| 1 | **2** |\n| 3 |",
                "<div class=\"table-wrap\"><table><tr><th>a</th><th>b</th></tr><tr><td>1</td><td><strong>2</strong></td></tr><tr><td>3</td><td></td></tr></table></div>",
            ),
            ("\n    # Indented\n    all over\n", "<h2>Indented</h2><p>all over</p>"),
        ] {
            assert_eq!(html(text), want, "{text}");
        }
    }

    #[test]
    fn hostile_text_is_quick_and_stays_inside() {
        let started = std::time::Instant::now();
        for piece in [
            "*a ", "**a ", "_a ", "[", "![", "[a](", "`", "` `` ", "> ", ">", "- ", "  - ", "\\",
            "~~", "|", "|-\n", "1. ", "***", "https://", "(", "*_", "a\n", "[a](b", "```\n",
            "[a]((", "- a\n\n", "> a\n",
        ] {
            for start in ["", "x", "\n"] {
                let out = html(&(start.to_string() + &piece.repeat(5_000)));
                assert!(!out.contains("<script"), "{piece}");
            }
        }
        // It takes well under a second. Anything that looks back and forth takes minutes.
        assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
        for text in [
            "<script>x</script>",
            "[<script>](\"><script>)",
            "`<script>`",
            "![\"><script>](x)",
        ] {
            assert!(!html(text).contains("<script"), "{text}");
        }
    }
}

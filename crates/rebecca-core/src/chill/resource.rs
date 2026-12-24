//! `resource Post`: list, show, create, edit and delete pages for a model, from one line.
//! The pages are written in Rebecca, so `rebecca eject Post` can hand them over for editing.

use super::ast::ModelDef;
use super::interp::humanize;

/// `BlogPost` as `blog_post`.
pub fn snake(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() && i > 0 {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// `post` as `posts`, `story` as `stories`, `person` as `people`.
pub fn plural(word: &str) -> String {
    const ODD: &[(&str, &str)] = &[
        ("person", "people"),
        ("child", "children"),
        ("man", "men"),
        ("woman", "women"),
        ("mouse", "mice"),
        ("foot", "feet"),
        ("tooth", "teeth"),
        ("goose", "geese"),
        ("news", "news"),
        ("fish", "fish"),
        ("sheep", "sheep"),
    ];
    // Only the last word changes: `blog_post`, `chat person`.
    let at = word.rfind(['_', ' ']).map_or(0, |i| i + 1);
    let (before, last) = word.split_at(at);
    if let Some((_, many)) = ODD.iter().find(|(one, _)| last.eq_ignore_ascii_case(one)) {
        return format!("{before}{many}");
    }
    let vowel_y = ["ay", "ey", "oy", "uy"].iter().any(|e| last.ends_with(e));
    if last.ends_with('y') && !vowel_y {
        format!("{before}{}ies", &last[..last.len() - 1])
    } else if ["s", "x", "z", "ch", "sh"]
        .iter()
        .any(|e| last.ends_with(e))
    {
        format!("{before}{last}es")
    } else {
        format!("{before}{last}s")
    }
}

/// Where a model's pages live, and what the top bar calls them.
pub fn path_and_label(model: &str) -> (String, String) {
    let many = plural(&snake(model));
    (format!("/{}", many.replace('_', "-")), humanize(&many))
}

/// Every address `resource Model` answers.
pub fn routes(model: &str) -> Vec<(&'static str, String)> {
    let (path, _) = path_and_label(model);
    [
        ("get", ""),
        ("get", "/new"),
        ("post", ""),
        ("get", "/:id"),
        ("get", "/:id/edit"),
        ("post", "/:id"),
        ("post", "/:id/delete"),
    ]
    .map(|(method, rest)| (method, format!("{path}{rest}")))
    .to_vec()
}

/// The pages, as Rebecca source.
pub fn code(m: &ModelDef, auth: bool) -> String {
    let name = &m.name;
    let var = snake(name);
    let one = humanize(name).to_lowercase();
    let (path, many) = path_and_label(name);
    let label = ["title", "name", "subject", "email", "question"]
        .iter()
        .find_map(|n| m.fields.iter().find(|f| f.name == *n))
        .or_else(|| m.fields.iter().find(|f| f.ty == "text"))
        .map(|f| f.name.clone());
    let title = match &label {
        Some(l) => format!("${var}.{l}"),
        None => format!("\"{} {{${var}.id}}\"", humanize(name)),
    };
    // With login on, a model that belongs to a User is private to change, but open to read.
    let owner = m
        .fields
        .iter()
        .find(|f| f.ty == "User" && auth)
        .map(|f| f.name.clone());
    let (login, find, set_owner, mine) = match &owner {
        Some(o) => (
            "  require_login()\n".to_string(),
            format!("  require_login()\n  ${var} = {name}.find($id)\n  unless ${var} and ${var}.{o}?.id == current_user().id {{ not_found() }}\n"),
            format!("  $form.{o} = current_user()\n"),
            format!("${var}.{o}?.id == current_user()?.id and logged_in()"),
        ),
        None => (
            String::new(),
            format!("  ${var} = {name}.find($id)\n  unless ${var} {{ not_found() }}\n"),
            String::new(),
            "true".to_string(),
        ),
    };

    let mut card = String::new();
    let mut show = String::new();
    for f in m.fields.iter().filter(|f| Some(&f.name) != label.as_ref()) {
        let field = format!("${var}.{}", f.name);
        let text = humanize(&f.name);
        let line = |shown: String| {
            format!("      if {field} != null {{ text \"{text}: {{{shown}}}\" }}\n")
        };
        match f.ty.as_str() {
            "password" => {}
            "longtext" => {
                card.push_str(&format!("            if {field} {{ muted truncate({field}, 110) }}\n"));
                show.push_str(&format!("      if {field} {{ text {field} }}\n"));
            }
            "choice" => {
                card.push_str(&format!("            if {field} {{ badge {field} }}\n"));
                show.push_str(&format!("      if {field} {{ badge {field} }}\n"));
            }
            "bool" => {
                card.push_str(&format!("            if {field} {{ badge \"{text}\", \"success\" }}\n"));
                show.push_str(&format!("      if {field} {{ badge \"{text}\", \"success\" }}\n"));
            }
            "url" => show.push_str(&format!("      if {field} {{ link {field}, {field} }}\n")),
            "text" | "number" | "email" | "date" => {
                if ["price", "cost", "amount"].contains(&f.name.as_str()) {
                    show.push_str(&line(format!("money({field})")));
                } else {
                    show.push_str(&line(field.clone()));
                }
            }
            _ => show.push_str(&format!(
                "      if {field} {{ small \"{text}: \" + ({field}.name ?? {field}.title ?? {field}.email ?? \"#\" + {field}.id) }}\n"
            )),
        }
    }

    format!(
        r#"get "{path}" {{
  $page = {name}.paginate($query.page, 12)
  page "{many}" {{
    row.between {{
      heading "{many}"
      button "New {one}", to: "{path}/new"
    }}
    if $page.items {{
      grid {{
        for ${var} in $page.items {{
          card {{
            subheading {{ link {title}, to: "{path}/{{${var}.id}}" }}
{card}            small ago(${var}.created_at)
          }}
        }}
      }}
      if $page.total_pages > 1 {{ pagination $page, "{path}" }}
    }} else {{
      empty "Nothing here yet."
    }}
  }}
}}

get "{path}/new" {{
{login}  page "New {one}" {{
    narrow {{ card {{
      heading "New {one}"
      form {name}, to: "{path}"
    }} }}
  }}
}}

post "{path}" {{
{login}{set_owner}  ${var} = {name}.create($form)
  if ${var}.errors {{
    status 422
    page "New {one}" {{
      narrow {{ card {{
        heading "New {one}"
        form {name}, to: "{path}", record: ${var}
      }} }}
    }}
    return
  }}
  redirect "{path}/{{${var}.id}}", "Saved."
}}

get "{path}/:id" {{
  ${var} = {name}.find($id)
  unless ${var} {{ not_found() }}
  page {title} {{
    link "← {many}", to: "{path}"
    card {{
      heading {title}
{show}      small "Added " + ago(${var}.created_at)
      if {mine} {{
        row {{
          button "Edit", to: "{path}/{{${var}.id}}/edit", tone: "ghost"
          button "Delete", post: "{path}/{{${var}.id}}/delete", tone: "danger"
        }}
      }}
    }}
  }}
}}

get "{path}/:id/edit" {{
{find}  page "Edit {one}" {{
    narrow {{ card {{
      heading "Edit {one}"
      form {name}, to: "{path}/{{$id}}", record: ${var}
    }} }}
  }}
}}

post "{path}/:id" {{
{find}{set_owner}  ${var} = ${var}.update($form)
  if ${var}.errors {{
    status 422
    page "Edit {one}" {{
      narrow {{ card {{
        heading "Edit {one}"
        form {name}, to: "{path}/{{$id}}", record: ${var}
      }} }}
    }}
    return
  }}
  redirect "{path}/{{$id}}", "Saved."
}}

post "{path}/:id/delete" {{
{find}  ${var}.delete()
  redirect "{path}", "Deleted."
}}
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chill::ast::Stmt;
    use crate::chill::parser::parse;

    #[test]
    fn words_become_plural() {
        for (one, many) in [
            ("post", "posts"),
            ("story", "stories"),
            ("day", "days"),
            ("box", "boxes"),
            ("person", "people"),
            ("blog_child", "blog_children"),
        ] {
            assert_eq!(plural(one), many);
        }
        assert_eq!(
            path_and_label("BlogPost"),
            ("/blog-posts".into(), "Blog posts".into())
        );
    }

    #[test]
    fn the_generated_pages_parse_for_every_kind_of_field() {
        let src = "model BlogPost { title: text required, body: longtext, mood: choice(\"a\", \"b\"), live: bool, price: number, site: url, when: date, owner: User, secret: password }\nmodel Bare { n: number }";
        for s in parse(src).program {
            let Stmt::Model(m) = s else { panic!() };
            for auth in [true, false] {
                let source = code(&m, auth);
                let parsed = parse(&source);
                assert!(parsed.errors.is_empty(), "{:?}\n{source}", parsed.errors);
                let made: Vec<_> = parsed
                    .program
                    .iter()
                    .map(|s| match s {
                        Stmt::Route(r) => (r.method.clone(), r.path.clone()),
                        _ => panic!("only routes"),
                    })
                    .collect();
                let listed: Vec<_> = routes(&m.name)
                    .into_iter()
                    .map(|(m, p)| (m.to_string(), p))
                    .collect();
                assert_eq!(made, listed);
            }
        }
    }
}

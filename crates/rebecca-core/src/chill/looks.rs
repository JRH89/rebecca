//! Connects styles to a running app: collects `style`, `theme` and `animation` blocks, fills in
//! their `$variables`, and checks the names in `card.fancy`.

use std::rc::Rc;
use std::sync::Arc;

use super::ast::{
    AnimationDef, Expr, StyleBody, StyleDef, StylePart, StyleProp, StyleValue, ThemeDef,
};
use super::interp::{closest, Interp, Unwind, R, UI_BUILTINS};
use super::parser::parse_style_value;
use super::style::{self, theme::Theme, Problem};
use super::value::Value;
use crate::span::Span;

/// An app's finished look. Compiled when the app loads, then shared by every request.
#[derive(Debug, Default)]
pub struct Look {
    pub theme: Theme,
    /// The whole stylesheet.
    pub css: String,
    /// Names that can follow an element, like `fancy` in `card.fancy`.
    pub names: Vec<String>,
}

#[derive(Default)]
pub struct Looks {
    styles: Vec<(Rc<str>, StyleDef)>,
    themes: Vec<(Rc<str>, ThemeDef)>,
    animations: Vec<(Rc<str>, AnimationDef)>,
    pub ready: Option<Arc<Look>>,
}

impl Looks {
    pub fn add_style(&mut self, file: &Rc<str>, def: &StyleDef) {
        if self.ready.is_none() {
            self.styles.push((file.clone(), def.clone()));
        }
    }
    pub fn add_theme(&mut self, file: &Rc<str>, def: &ThemeDef) {
        if self.ready.is_none() {
            self.themes.push((file.clone(), def.clone()));
        }
    }
    pub fn add_animation(&mut self, file: &Rc<str>, def: &AnimationDef) {
        if self.ready.is_none() {
            self.animations.push((file.clone(), def.clone()));
        }
    }
}

impl Interp<'_> {
    fn style_error(&self, p: Problem) -> Unwind {
        self.err(p.span, p.message, p.hint)
    }

    /// Compile every style in the app, unless an earlier request already did.
    pub(super) fn compile_styles(&mut self) -> R<()> {
        if let Some(look) = &self.looks.ready {
            self.config.accent = look.theme.accent().css();
            return Ok(());
        }
        let mut theme = Theme::with_accent(&self.config.accent);
        for (file, def) in std::mem::take(&mut self.looks.themes) {
            self.file = file;
            if let Some((name, _)) = &def.preset {
                theme.apply_preset(name);
            }
            let body = self.fill_in(&def.body)?;
            theme.apply(&body).map_err(|p| self.style_error(p))?;
        }
        let mut files = Vec::new();
        let mut styles = Vec::new();
        for (file, mut def) in std::mem::take(&mut self.looks.styles) {
            self.file = file.clone();
            def.body = self.fill_in(&def.body)?;
            styles.push((files.len(), def));
            files.push(file);
        }
        let mut animations = Vec::new();
        for (file, mut def) in std::mem::take(&mut self.looks.animations) {
            self.file = file.clone();
            for (_, body) in &mut def.frames {
                *body = self.fill_in(body)?;
            }
            animations.push((files.len(), def));
            files.push(file);
        }
        let css = style::compile(&theme, &animations, &styles).map_err(|(i, p)| {
            self.file = files[i].clone();
            self.style_error(p)
        })?;
        self.config.accent = theme.accent().css();
        self.looks.ready = Some(Arc::new(Look {
            css: style::stylesheet(&theme, &css),
            names: style::names(&styles),
            theme,
        }));
        Ok(())
    }

    /// Replace the `$variables` and `{...}` in a style with their values.
    fn fill_in(&mut self, body: &StyleBody) -> R<StyleBody> {
        let mut out = StyleBody::default();
        for p in &body.props {
            out.props.push(StyleProp {
                values: self.fill_in_values(&p.values)?,
                ..p.clone()
            });
        }
        for part in &body.parts {
            out.parts.push(StylePart {
                body: self.fill_in(&part.body)?,
                ..part.clone()
            });
        }
        Ok(out)
    }

    fn fill_in_values(&mut self, values: &[StyleValue]) -> R<Vec<StyleValue>> {
        let mut out = Vec::new();
        for v in values {
            match v {
                StyleValue::Expr(e) => {
                    let value = self.eval(e)?;
                    out.extend(self.style_values(&value, e.span())?);
                }
                StyleValue::Call(name, args, span) => {
                    let mut filled = Vec::new();
                    for a in args {
                        filled.push(self.fill_in_values(a)?);
                    }
                    out.push(StyleValue::Call(name.clone(), filled, *span));
                }
                other => out.push(other.clone()),
            }
        }
        Ok(out)
    }

    /// A value from the program as style values: `20`, `"2 solid red"`, `true`.
    fn style_values(&self, value: &Value, span: Span) -> R<Vec<StyleValue>> {
        Ok(match value {
            Value::Num(n) => vec![StyleValue::Num(*n, String::new(), span)],
            Value::Bool(b) => vec![StyleValue::Word(b.to_string(), span)],
            Value::Str(text) => {
                parse_style_value(text, span).map_err(|d| self.err(span, d.message, d.hint))?
            }
            Value::List(items) => {
                let mut out = Vec::new();
                for v in items.borrow().iter() {
                    out.extend(self.style_values(v, span)?);
                }
                out
            }
            other => {
                return Err(self.err(
                    span,
                    format!("A {} can't be used in a style.", other.type_name()),
                    Some("Use a number, or text like \"purple\".".into()),
                ))
            }
        })
    }

    /// `card(padding: 20)`: the CSS for one element's named values.
    pub(super) fn inline_style(&self, named: &[(String, Value, Span)]) -> R<String> {
        let mut props = Vec::new();
        for (name, value, span) in named {
            // `bold: $important` turns a style on or off.
            match value {
                Value::Null | Value::Bool(false) => continue,
                _ => {}
            }
            let values = match value {
                Value::Bool(true) => vec![],
                v => self.style_values(v, *span)?,
            };
            props.push(StyleProp {
                name: name.clone(),
                values,
                span: *span,
            });
        }
        let look = self.look();
        style::inline(&props, &look.theme).map_err(|p| self.style_error(p))
    }

    /// The app's look, or the plain one in a script that never served a page.
    pub fn look(&self) -> Arc<Look> {
        self.looks.ready.clone().unwrap_or_default()
    }

    /// `card.fancy.wide` as an element and its styles, if that's what `callee` is.
    pub(super) fn styled_element(
        &self,
        callee: &Expr,
    ) -> Option<(&'static str, Vec<(String, Span)>)> {
        let mut path = Vec::new();
        let mut at = callee;
        while let Expr::Member {
            object, name, span, ..
        } = at
        {
            path.push((name.clone(), *span));
            at = object;
        }
        let Expr::Ident(root, _) = at else {
            return None;
        };
        if path.is_empty() || self.globals.contains_key(root) {
            return None;
        }
        path.reverse();
        let element = UI_BUILTINS.iter().find(|n| *n == root)?;
        Some((element, path))
    }

    /// Turn style names into classes, catching the ones that don't exist.
    pub(super) fn check_looks(&self, path: Vec<(String, Span)>) -> R<String> {
        let look = self.look();
        let mut classes = Vec::new();
        for (name, span) in path {
            let built_in = style::LOOKS.iter().map(|(n, _)| *n);
            if !look.names.contains(&name) && !built_in.clone().any(|n| n == name) {
                let hint = closest(&name, look.names.iter().map(String::as_str).chain(built_in))
                    .map(|c| format!("Did you mean `.{c}`?"))
                    .unwrap_or_else(|| {
                        format!("Make one with `style {name} {{ ... }}`, in any file.")
                    });
                return Err(self.err(
                    span,
                    format!("There's no style called `{name}`."),
                    Some(hint),
                ));
            }
            classes.push(style::class_for(&name));
        }
        Ok(classes.join(" "))
    }
}

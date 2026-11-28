//! One-line text for the parts of the tree that never break across lines: generic
//! parameter lists, types, paths, patterns and enum variants. They are short, so the builder
//! prints them as plain strings instead of documents.

use crate::analysis::syntax::ast::*;

pub(super) fn generics(g: &[Ident]) -> String {
    if g.is_empty() {
        String::new()
    } else {
        format!(
            "<{}>",
            g.iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

pub(super) fn ty_str(t: &Type) -> String {
    match &t.kind {
        TypeKind::Path { name, args } => {
            if args.is_empty() {
                name.name.clone()
            } else {
                format!(
                    "{}<{}>",
                    name.name,
                    args.iter().map(ty_str).collect::<Vec<_>>().join(", ")
                )
            }
        }
        TypeKind::Array(e) => format!("[{}]", ty_str(e)),
        TypeKind::Tuple(ts) => {
            format!("({})", ts.iter().map(ty_str).collect::<Vec<_>>().join(", "))
        }
        TypeKind::Fn { params, ret } => {
            let mut s = format!(
                "fn({})",
                params.iter().map(ty_str).collect::<Vec<_>>().join(", ")
            );
            if let Some(r) = ret {
                s.push_str(" -> ");
                s.push_str(&ty_str(r));
            }
            s
        }
        TypeKind::Never => "!".into(),
        TypeKind::Error => String::new(),
    }
}

pub(super) fn path_str(p: &Path) -> String {
    p.segments
        .iter()
        .map(|s| s.name.as_str())
        .collect::<Vec<_>>()
        .join("::")
}

fn pat_list(ps: &[Pattern]) -> String {
    ps.iter().map(pat_str).collect::<Vec<_>>().join(", ")
}

pub(super) fn pat_str(p: &Pattern) -> String {
    match &p.kind {
        PatKind::Wild => "_".into(),
        PatKind::Binding { mutable, name } => {
            format!("{}{}", if *mutable { "mut " } else { "" }, name.name)
        }
        PatKind::Lit(Lit::Unit) => "()".into(),
        PatKind::Lit(_) => String::new(), // replaced by source text in `pat` (needs the source)
        PatKind::Tuple(ps) if ps.len() == 1 => format!("({},)", pat_str(&ps[0])),
        PatKind::Tuple(ps) => format!("({})", pat_list(ps)),
        PatKind::Or(alts) => alts
            .iter()
            .map(|a| {
                if matches!(a.kind, PatKind::Or(_)) {
                    format!("({})", pat_str(a))
                } else {
                    pat_str(a)
                }
            })
            .collect::<Vec<_>>()
            .join(" | "),
        PatKind::Adt { path, fields } => match fields {
            PatFields::Unit => path_str(path),
            PatFields::Tuple(ps) => format!("{}({})", path_str(path), pat_list(ps)),
            PatFields::Struct { fields, rest } => {
                let mut parts: Vec<String> = fields.iter().map(field_pat_str).collect();
                if *rest {
                    parts.push("..".into());
                }
                if parts.is_empty() {
                    format!("{} {{}}", path_str(path))
                } else {
                    format!("{} {{ {} }}", path_str(path), parts.join(", "))
                }
            }
        },
        PatKind::Error => String::new(),
    }
}

pub(super) fn field_pat_str(f: &FieldPat) -> String {
    match &f.pat.kind {
        PatKind::Binding { mutable, name }
            if f.pat.span == f.name.span && name.name == f.name.name =>
        {
            format!("{}{}", if *mutable { "mut " } else { "" }, f.name.name)
        }
        _ => format!("{}: {}", f.name.name, pat_str(&f.pat)),
    }
}

pub(super) fn variant_str(v: &Variant) -> String {
    match &v.kind {
        VariantKind::Unit => v.name.name.clone(),
        VariantKind::Tuple(ts) => format!(
            "{}({})",
            v.name.name,
            ts.iter().map(ty_str).collect::<Vec<_>>().join(", ")
        ),
        VariantKind::Struct(fs) => {
            if fs.is_empty() {
                format!("{} {{}}", v.name.name)
            } else {
                format!(
                    "{} {{ {} }}",
                    v.name.name,
                    fs.iter()
                        .map(|f| format!("{}: {}", f.name.name, ty_str(&f.ty)))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            }
        }
    }
}

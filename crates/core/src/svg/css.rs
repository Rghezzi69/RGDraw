//! A deliberately small CSS subset for `<style>` elements, enough for the
//! class-based styling that Illustrator, Figma and similar tools export.
//!
//! Supported selectors: `*`, `tag`, `.class`, `#id`, `tag.class`, `.a.b`, and
//! comma-separated lists of these. Rules with other selectors (descendant
//! combinators, attribute selectors, pseudo-classes) and at-rules are skipped,
//! with a note in the warnings.

#[derive(Debug, Clone)]
pub struct Rule {
    sel: Simple,
    /// (id, class, type) counts, compared lexicographically.
    pub specificity: (u32, u32, u32),
    pub order: usize,
    pub decls: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default)]
struct Simple {
    tag: Option<String>,
    id: Option<String>,
    classes: Vec<String>,
}

#[derive(Debug, Default, Clone)]
pub struct StyleSheet {
    pub rules: Vec<Rule>,
}

impl StyleSheet {
    pub fn parse(src: &str, warnings: &mut Vec<String>) -> StyleSheet {
        let src = strip_comments(src);
        let mut rules = Vec::new();
        let mut rest = src.as_str();
        while let Some(open) = rest.find('{') {
            let prelude = rest[..open].trim();
            let Some(close) = matching_brace(&rest[open..]) else { break };
            let body = &rest[open + 1..open + close];
            rest = &rest[open + close + 1..];
            if prelude.starts_with('@') {
                warnings.push(format!("CSS at-rule ignored: {}", prelude.split_whitespace().next().unwrap_or("@")));
                continue;
            }
            let decls = declarations(body);
            for sel in prelude.split(',') {
                match Simple::parse(sel.trim()) {
                    Some(s) => {
                        let spec = (
                            s.id.is_some() as u32,
                            s.classes.len() as u32,
                            s.tag.as_ref().is_some_and(|t| t != "*") as u32,
                        );
                        rules.push(Rule { sel: s, specificity: spec, order: rules.len(), decls: decls.clone() });
                    }
                    None => warnings.push(format!("CSS selector not supported: {}", sel.trim())),
                }
            }
        }
        StyleSheet { rules }
    }

    /// Declarations that apply to an element, in cascade order (later wins).
    pub fn matching(&self, tag: &str, id: Option<&str>, classes: &[&str]) -> Vec<&(String, String)> {
        let mut hits: Vec<&Rule> = self.rules.iter().filter(|r| r.sel.matches(tag, id, classes)).collect();
        hits.sort_by_key(|r| (r.specificity, r.order));
        let mut out = Vec::new();
        for r in hits {
            out.extend(r.decls.iter());
        }
        out
    }
}

impl Simple {
    fn parse(s: &str) -> Option<Simple> {
        if s.is_empty() || s.contains(|c: char| c.is_whitespace() || "[]:>+~()".contains(c)) {
            return None;
        }
        let mut out = Simple::default();
        let mut i = 0;
        let b = s.as_bytes();
        // Leading type selector.
        let tag_end = s.find(['.', '#']).unwrap_or(s.len());
        if tag_end > 0 {
            out.tag = Some(s[..tag_end].to_string());
        }
        i += tag_end;
        while i < b.len() {
            let kind = b[i];
            let end = s[i + 1..].find(['.', '#']).map_or(s.len(), |e| e + i + 1);
            let name = &s[i + 1..end];
            if name.is_empty() {
                return None;
            }
            match kind {
                b'.' => out.classes.push(name.to_string()),
                b'#' => out.id = Some(name.to_string()),
                _ => return None,
            }
            i = end;
        }
        Some(out)
    }

    fn matches(&self, tag: &str, id: Option<&str>, classes: &[&str]) -> bool {
        if let Some(t) = &self.tag {
            if t != "*" && t != tag {
                return false;
            }
        }
        if let Some(want) = &self.id {
            if id != Some(want.as_str()) {
                return false;
            }
        }
        self.classes.iter().all(|c| classes.contains(&c.as_str()))
    }
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        match rest[i + 2..].find("*/") {
            Some(j) => rest = &rest[i + 2 + j + 2..],
            None => return out,
        }
    }
    out.push_str(rest);
    // CDATA markers sometimes survive inside <style>.
    out.replace("<![CDATA[", "").replace("]]>", "")
}

fn matching_brace(s: &str) -> Option<usize> {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Parse `a: b; c: d` (used for both rule bodies and `style` attributes).
/// `!important` is stripped and otherwise ignored.
pub fn declarations(body: &str) -> Vec<(String, String)> {
    body.split(';')
        .filter_map(|d| {
            let (k, v) = d.split_once(':')?;
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().trim_end_matches("!important").trim();
            (!k.is_empty() && !v.is_empty()).then(|| (k, v.to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_order() {
        let mut w = Vec::new();
        let css = "/* c */ .a{fill:red} rect{fill:blue;stroke:green} #x{fill:black} .a.b{stroke:none}\n\
                   @media print { .a { fill: pink } } g .a{fill:white}";
        let ss = StyleSheet::parse(css, &mut w);
        assert_eq!(w.len(), 2, "{w:?}");
        let m: Vec<_> = ss.matching("rect", Some("x"), &["a", "b"]).into_iter().cloned().collect();
        // type < class < (class+class) < id
        assert_eq!(
            m,
            vec![
                ("fill".into(), "blue".into()),
                ("stroke".into(), "green".into()),
                ("fill".into(), "red".into()),
                ("stroke".into(), "none".into()),
                ("fill".into(), "black".into()),
            ]
        );
    }

    #[test]
    fn decls() {
        assert_eq!(
            declarations("fill:#fff ; stroke-width: 2px !important;;"),
            vec![("fill".into(), "#fff".into()), ("stroke-width".into(), "2px".into())]
        );
    }
}

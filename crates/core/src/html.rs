use crate::config::{Constraint, valid_id};
use crate::{Policy, PurifierError, ResourceLimits, css, tree, uri};
use html5ever::ns;
use std::collections::BTreeSet;

const MAX_PASSES: usize = 4;
const VOID: &[&str] = &["area", "br", "col", "hr", "img", "source", "track", "wbr"];
const BLOCK: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "caption",
    "center",
    "colgroup",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "li",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "tr",
    "ul",
];
const INLINE: &[&str] = &[
    "a", "abbr", "area", "audio", "b", "bdi", "bdo", "big", "br", "cite", "code", "col", "del", "dfn", "em",
    "i", "iframe", "img", "ins", "kbd", "mark", "q", "rp", "rt", "ruby", "s", "samp", "small", "source",
    "span", "strike", "strong", "sub", "sup", "time", "track", "tt", "u", "var", "video", "wbr",
];
const TRANSITIONAL: &[&str] = &["big", "center", "s", "strike", "tt", "u", "iframe"];
const TRASH: &[&str] = &[
    "applet",
    "base",
    "embed",
    "frame",
    "frameset",
    "link",
    "math",
    "meta",
    "noembed",
    "noframes",
    "noscript",
    "object",
    "plaintext",
    "script",
    "style",
    "svg",
    "template",
    "textarea",
    "title",
    "xmp",
    "form",
    "input",
    "select",
    "button",
    "option",
    "optgroup",
];
const FORMATTING: &[&str] = &[
    "a", "b", "big", "em", "i", "s", "small", "strike", "strong", "tt", "u",
];

type Attrs = Vec<(String, String)>;

struct Element {
    tag: String,
    attrs: Attrs,
    children: Vec<usize>,
    block: bool,
    inline_children: bool,
}

enum Node {
    Text(String),
    Element(Element),
}

impl Node {
    fn meaningful(&self) -> bool {
        match self {
            Self::Text(text) => !text.trim_matches(html_space).is_empty(),
            Self::Element(_) => true,
        }
    }

    fn is_block(&self) -> bool {
        matches!(self, Self::Element(Element { block: true, .. }))
    }
    fn is_paragraph(&self) -> bool {
        matches!(self, Self::Element(Element { tag, .. }) if tag == "p")
    }
}

enum Visit {
    Enter {
        source: usize,
        target: usize,
        depth: usize,
    },
    Finish {
        target: usize,
        parent: usize,
    },
}

pub(crate) fn clean(policy: &Policy, input: &str) -> Result<String, PurifierError> {
    let mut current = sanitize(policy, input)?;
    if current == input {
        return Ok(current);
    }
    // With filtered ancestors, certain repaired nodes can acquire a different
    // context upon insertion into a document. Return only a fixed point of the
    // same HTML5 fragment pipeline, with a bounded number of passes.
    for _ in 1..MAX_PASSES {
        let next = sanitize(policy, &current)?;
        if next == current {
            return Ok(current);
        }
        current = next;
    }
    Err(PurifierError::UnstableFragment)
}

fn sanitize(policy: &Policy, input: &str) -> Result<String, PurifierError> {
    let limits = policy.limits;
    if input.len() > limits.max_bytes() || !within_token_budget(input, limits) {
        return Err(PurifierError::ResourceLimit);
    }
    let source = tree::parse(input, limits)?;
    let mut output = vec![Node::Element(Element {
        tag: String::new(),
        attrs: Vec::new(),
        children: Vec::new(),
        block: true,
        inline_children: false,
    })];
    let mut walk = vec![Visit::Enter {
        source: 0,
        target: 0,
        depth: 0,
    }];
    let mut ids = BTreeSet::new();
    while let Some(visit) = walk.pop() {
        let (source_id, mut target, depth) = match visit {
            Visit::Finish { target, parent } => {
                if retain(&output, target, policy.remove_empty) {
                    attach(&mut output, parent, target);
                }
                continue;
            }
            Visit::Enter {
                source,
                target,
                depth,
            } => (source, target, depth),
        };
        if depth > limits.max_depth() {
            return Err(PurifierError::ResourceLimit);
        }
        let node = &source[source_id];
        match &node.kind {
            tree::Kind::Text(text) => append_text(&mut output, target, text),
            tree::Kind::Element { attrs, explicit, .. } => {
                let name = &node.id.name;
                let tag: &str = &name.local;
                if name.ns != ns!(html) || TRASH.contains(&tag) || (tag == "iframe" && !policy.safe_iframe) {
                    continue;
                }
                let custom = policy.definitions.elements.get(tag);
                let block = BLOCK.contains(&tag) || custom.is_some_and(|rule| rule.block);
                // Only omit implied table groups or reconstructed formatting, not
                // real source elements with otherwise identical spelling.
                let synthetic = !*explicit && (tag == "tbody" || tag == "p" || FORMATTING.contains(&tag));
                let inline_parent = matches!(&output[target], Node::Element(el) if el.inline_children);
                if !synthetic
                    && (block || INLINE.contains(&tag) || custom.is_some())
                    && (!policy.strict || !TRANSITIONAL.contains(&tag))
                    && policy.permits_element(tag)
                    && !(block && inline_parent)
                {
                    let Some(attrs) = attributes(policy, tag, attrs, &mut ids) else {
                        continue;
                    };
                    let index = output.len();
                    output.push(Node::Element(Element {
                        tag: tag.into(),
                        attrs,
                        children: Vec::new(),
                        block,
                        inline_children: inline_parent || custom.is_some_and(|rule| rule.inline_children),
                    }));
                    walk.push(Visit::Finish {
                        target: index,
                        parent: target,
                    });
                    target = index;
                } else if tag == "iframe" {
                    continue;
                }
            }
            tree::Kind::Other => {}
        }
        walk.extend(node.children.iter().rev().map(|&source| Visit::Enter {
            source,
            target,
            depth: depth + 1,
        }));
    }
    if policy.paragraph && policy.permits_element("p") {
        paragraphs(&mut output);
    }
    serialize(&output, policy.bare_void, limits.max_bytes())
}

// Check every potential tag opener, even inside comments, quoted values, or
// raw text. Those contexts can make a candidate spurious, but they cannot hide
// a real opener. The shared scan budget bounds work on overlapping candidates.
fn within_token_budget(input: &str, limits: ResourceLimits) -> bool {
    let (mut angles, mut attrs_left, mut scan_left) = (
        0usize,
        limits.max_total_attrs(),
        limits.max_bytes().saturating_mul(4),
    );
    let bytes = input.as_bytes();
    for (offset, _) in bytes.iter().enumerate().filter(|&(_, byte)| *byte == b'<') {
        angles += 1;
        if angles > limits.max_markup() {
            return false;
        }
        let tail = &bytes[offset + 1..];
        let tail = tail.strip_prefix(b"/").unwrap_or(tail);
        if tail.first().is_some_and(u8::is_ascii_alphabetic)
            && !within_tag_budget(tail, limits.max_tag_attrs(), &mut attrs_left, &mut scan_left)
        {
            return false;
        }
    }
    true
}

fn within_tag_budget(
    tag: &[u8],
    max_tag_attrs: usize,
    attrs_left: &mut usize,
    scan_left: &mut usize,
) -> bool {
    enum State {
        TagName,
        BeforeAttr,
        AttrName,
        AfterAttr,
        BeforeValue,
        Quoted(u8),
        Unquoted,
    }

    use State::*;
    let mut state = TagName;
    let mut attr_count = 0;
    for &byte in tag {
        if *scan_left == 0 {
            return false;
        }
        *scan_left -= 1;
        if byte == b'>' && !matches!(state, Quoted(_)) {
            return true;
        }

        // Track the attribute delimiters as the tokenizer does. In particular,
        // a slash in an unquoted value is not a delimiter, and an attribute can
        // start immediately after a quoted value (even without whitespace).
        let space = html_space(char::from(byte));
        state = match state {
            TagName if space || byte == b'/' => BeforeAttr,
            BeforeAttr | AfterAttr if space => state,
            BeforeAttr | AfterAttr | AttrName if byte == b'/' => BeforeAttr,
            AfterAttr | AttrName if byte == b'=' => BeforeValue,
            BeforeAttr | AfterAttr => {
                attr_count += 1;
                if attr_count > max_tag_attrs || *attrs_left == 0 {
                    return false;
                }
                *attrs_left -= 1;
                AttrName
            }
            AttrName if space => AfterAttr,
            BeforeValue if space => BeforeValue,
            BeforeValue if matches!(byte, b'\'' | b'"') => Quoted(byte),
            BeforeValue => Unquoted,
            Quoted(quote) if byte == quote => BeforeAttr,
            Unquoted if space => BeforeAttr,
            _ => state,
        };
    }
    true
}

fn html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0c')
}

fn retain(nodes: &[Node], index: usize, remove_empty: bool) -> bool {
    let Node::Element(node) = &nodes[index] else {
        return true;
    };
    !remove_empty
        || VOID.contains(&node.tag.as_str())
        || node.tag == "iframe"
        || node
            .attrs
            .iter()
            .any(|(name, _)| matches!(name.as_str(), "id" | "src"))
        || node.children.iter().any(|&child| nodes[child].meaningful())
}

fn attach(nodes: &mut [Node], parent: usize, child: usize) {
    if let Node::Element(parent) = &mut nodes[parent] {
        parent.children.push(child);
    }
}

fn append_text(nodes: &mut Vec<Node>, parent: usize, text: &str) {
    if text.is_empty() {
        return;
    }
    if let Node::Element(parent_node) = &nodes[parent]
        && let Some(&last) = parent_node.children.last()
        && let Node::Text(previous) = &mut nodes[last]
    {
        previous.push_str(text);
        return;
    }
    let index = nodes.len();
    nodes.push(Node::Text(text.into()));
    attach(nodes, parent, index);
}

fn attributes(
    policy: &Policy,
    tag: &str,
    input: &[html5ever::Attribute],
    ids: &mut BTreeSet<String>,
) -> Option<Attrs> {
    let mut result = Vec::new();
    for attr in input {
        if attr.name.ns != ns!() || attr.name.prefix.is_some() {
            continue;
        }
        let name: &str = &attr.name.local;
        if name.starts_with("on") || !policy.permits_attr(tag, name) {
            continue;
        }
        if let Some(value) = attr_value(policy, tag, name, &attr.value) {
            result.push((name.into(), value));
        }
    }
    if matches!(tag, "img" | "source" | "track")
        && !result
            .iter()
            .any(|(name, value)| name == "src" && !value.is_empty())
    {
        return None;
    }
    for ((scope, name), rule) in &policy.definitions.attributes {
        if rule.required && (scope == tag || scope == "*") && !result.iter().any(|(attr, _)| attr == name) {
            return None;
        }
    }
    result.retain(|(name, value)| name != "id" || ids.insert(value.clone()));
    if tag == "a" {
        link_attrs(policy, &mut result);
    }
    Some(result)
}

fn attr_value(policy: &Policy, tag: &str, name: &str, value: &str) -> Option<String> {
    let value = value.trim_matches(html_space);
    if value.chars().any(|c| c.is_control() && !html_space(c)) {
        return None;
    }
    if let Some(rule) = policy
        .definitions
        .attributes
        .get(&(tag.into(), name.into()))
        .or_else(|| policy.definitions.attributes.get(&("*".into(), name.into())))
    {
        return match &rule.constraint {
            Constraint::Text => Some(value.into()),
            Constraint::Integer => value.parse::<i32>().ok().map(|n| n.to_string()),
            Constraint::Bool => Some(String::new()),
            Constraint::Enum(variants) => variants.contains(value).then(|| value.into()),
        };
    }
    if policy
        .definitions
        .elements
        .get(tag)
        .is_none_or(|rule| rule.common)
    {
        match name {
            "id" if policy.enable_id && valid_id(value) => {
                return Some(if value.starts_with(&policy.id_prefix) {
                    value.into()
                } else {
                    format!("{}{value}", policy.id_prefix)
                });
            }
            "class" => {
                let tokens: Vec<_> = value
                    .split(html_space)
                    .filter(|token| !token.is_empty())
                    .collect();
                return (!tokens.is_empty()
                    && tokens.iter().all(|token| {
                        token
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
                    }))
                .then(|| tokens.join(" "));
            }
            "style" => return css::sanitize(value, policy),
            "title" => return Some(value.into()),
            "lang" if !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
                return Some(value.into());
            }
            "dir" => return enum_value(value, &["ltr", "rtl", "auto"]),
            _ => {}
        }
    }
    match (tag, name) {
        ("iframe", "src") => uri::iframe(value, policy).map(String::from),
        ("a", "href")
        | ("blockquote" | "q" | "del" | "ins", "cite")
        | ("img" | "audio" | "video" | "source" | "track", "src")
        | ("video", "poster") => uri::validate(value, policy).map(|uri| uri.value.into()),
        ("a", "target") => policy.targets.contains(value).then(|| value.into()),
        ("a", "rel") => relation(value),
        ("img", "alt") | ("time" | "ins" | "del", "datetime") | ("track", "label" | "srclang") => {
            Some(value.into())
        }
        ("img" | "iframe" | "video" | "table" | "td" | "th", "width" | "height")
        | ("table", "border" | "cellpadding" | "cellspacing") => dimension(value),
        ("td" | "th", "rowspan" | "colspan") | ("col" | "colgroup", "span") => value
            .parse::<u16>()
            .ok()
            .filter(|&value| value > 0 && value <= 1000)
            .map(|n| n.to_string()),
        ("th" | "td", "scope") => enum_value(value, &["row", "col", "rowgroup", "colgroup"]),
        ("ol", "start") | ("li", "value") => value.parse::<i32>().ok().map(|n| n.to_string()),
        ("iframe", "allowfullscreen")
        | ("ol", "reversed")
        | ("audio" | "video", "controls" | "muted" | "loop")
        | ("details", "open")
        | ("track", "default") => Some(String::new()),
        ("audio" | "video", "preload") => enum_value(value, &["none", "metadata", "auto"]),
        ("track", "kind") => enum_value(
            value,
            &["subtitles", "captions", "descriptions", "chapters", "metadata"],
        ),
        _ => None,
    }
}

fn dimension(value: &str) -> Option<String> {
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .parse::<u8>()
            .ok()
            .filter(|&value| value <= 100)
            .map(|n| format!("{n}%"));
    }
    value.parse::<u16>().ok().map(|n| n.to_string())
}

fn enum_value(value: &str, allowed: &[&str]) -> Option<String> {
    let canonical = value.to_ascii_lowercase();
    allowed.contains(&canonical.as_str()).then_some(canonical)
}

fn relation(value: &str) -> Option<String> {
    let mut out = Vec::new();
    for token in value.split_ascii_whitespace() {
        let normalized = token.to_ascii_lowercase();
        if [
            "nofollow",
            "noreferrer",
            "noopener",
            "ugc",
            "sponsored",
            "external",
            "license",
            "tag",
            "author",
            "help",
            "bookmark",
        ]
        .contains(&normalized.as_str())
            && !out.contains(&normalized)
        {
            out.push(normalized);
        }
    }
    (!out.is_empty()).then(|| out.join(" "))
}

fn link_attrs(policy: &Policy, attrs: &mut Attrs) {
    let external = attrs
        .iter()
        .find(|(name, _)| name == "href")
        .and_then(|(_, value)| uri::validate(value, policy))
        .is_some_and(|uri| uri.external);
    let target_at = attrs.iter().position(|(name, _)| name == "target");
    let allow_rel = policy.permits_attr("a", "rel");
    if external && policy.target_blank && allow_rel && policy.permits_attr("a", "target") {
        if let Some(index) = target_at {
            attrs[index].1 = "_blank".into();
        } else {
            attrs.push(("target".into(), "_blank".into()));
        }
    }
    let needs_rel = attrs.iter().any(|(name, value)| {
        name == "target" && !matches!(value.to_ascii_lowercase().as_str(), "_self" | "_parent" | "_top")
    });
    if needs_rel && !allow_rel {
        attrs.retain(|(name, _)| name != "target");
    }
    let nofollow = external && policy.nofollow;
    if allow_rel && (needs_rel || nofollow) {
        let index = attrs.iter().position(|(name, _)| name == "rel");
        let mut tokens: Vec<_> = index
            .map(|i| attrs[i].1.split_ascii_whitespace().map(String::from).collect())
            .unwrap_or_default();
        if needs_rel {
            tokens.retain(|token| !matches!(token.as_str(), "noreferrer" | "noopener"));
            tokens.extend(["noreferrer".into(), "noopener".into()]);
        }
        if nofollow && !tokens.iter().any(|token| token == "nofollow") {
            tokens.push("nofollow".into());
        }
        let value = tokens.join(" ");
        if let Some(index) = index {
            attrs[index].1 = value;
        } else {
            attrs.push(("rel".into(), value));
        }
    }
}

fn paragraphs(nodes: &mut Vec<Node>) {
    let Node::Element(root) = &mut nodes[0] else {
        return;
    };
    let original = std::mem::take(&mut root.children);
    let mut blocks = Vec::new();
    let mut run = Vec::new();
    for child in original {
        if nodes[child].is_block() {
            flush(nodes, &mut blocks, &mut run);
            blocks.push(child);
            continue;
        }
        if let Node::Text(text) = &mut nodes[child] {
            let text = std::mem::take(text);
            let mut start = 0;
            let mut newline = None;
            for (i, ch) in text.char_indices() {
                if ch == '\n' {
                    if let Some(previous) = newline.take() {
                        add_text(nodes, &mut run, &text[start..previous]);
                        flush(nodes, &mut blocks, &mut run);
                        start = i + 1;
                    } else {
                        newline = Some(i);
                    }
                } else if !html_space(ch) {
                    newline = None;
                }
            }
            add_text(nodes, &mut run, &text[start..]);
        } else {
            run.push(child);
        }
    }
    flush(nodes, &mut blocks, &mut run);
    let mut previous = None;
    for block in blocks {
        if previous.is_some_and(|id: usize| nodes[id].is_paragraph()) {
            append_text(nodes, 0, "\n\n");
        }
        attach(nodes, 0, block);
        previous = Some(block);
    }
}

fn add_text(nodes: &mut Vec<Node>, run: &mut Vec<usize>, text: &str) {
    if !text.is_empty() {
        run.push(nodes.len());
        nodes.push(Node::Text(text.into()));
    }
}

fn flush(nodes: &mut Vec<Node>, output: &mut Vec<usize>, run: &mut Vec<usize>) {
    if let Some(&index) = run.first()
        && let Node::Text(text) = &mut nodes[index]
    {
        *text = text.trim_start_matches(html_space).to_owned();
    }
    if let Some(&index) = run.last()
        && let Node::Text(text) = &mut nodes[index]
    {
        text.truncate(text.trim_end_matches(html_space).len());
    }
    if run.iter().any(|&index| nodes[index].meaningful()) {
        output.push(nodes.len());
        nodes.push(Node::Element(Element {
            tag: "p".into(),
            attrs: Vec::new(),
            children: std::mem::take(run),
            block: true,
            inline_children: true,
        }));
    } else {
        run.clear();
    }
}

fn serialize(nodes: &[Node], bare_void: bool, max_bytes: usize) -> Result<String, PurifierError> {
    let mut output = String::new();
    let mut walk = vec![(0, false)];
    while let Some((index, closing)) = walk.pop() {
        match &nodes[index] {
            Node::Text(text) => escape(&mut output, text, false),
            Node::Element(node) if node.tag.is_empty() => {
                walk.extend(node.children.iter().rev().map(|&index| (index, false)))
            }
            Node::Element(node) if closing => {
                output.push_str("</");
                output.push_str(&node.tag);
                output.push('>');
            }
            Node::Element(node) => {
                output.push('<');
                output.push_str(&node.tag);
                for (name, value) in &node.attrs {
                    output.push(' ');
                    output.push_str(name);
                    output.push_str("=\"");
                    escape(&mut output, value, true);
                    output.push('"');
                }
                if VOID.contains(&node.tag.as_str()) {
                    output.push_str(if bare_void { ">" } else { " />" });
                } else {
                    output.push('>');
                    // HTML5 consumes the first LF immediately after a pre start tag.
                    if node.tag == "pre"
                        && matches!(node.children.first().map(|&i| &nodes[i]), Some(Node::Text(text)) if text.starts_with('\n'))
                    {
                        output.push('\n');
                    }
                    walk.push((index, true));
                    walk.extend(node.children.iter().rev().map(|&index| (index, false)));
                }
            }
        }
        if output.len() > max_bytes {
            return Err(PurifierError::ResourceLimit);
        }
    }
    Ok(output)
}

fn escape(output: &mut String, text: &str, attr: bool) {
    for ch in text.chars() {
        match ch {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' if attr => output.push_str("&quot;"),
            _ => output.push(ch),
        }
    }
}

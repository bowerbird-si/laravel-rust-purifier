#![no_main]

use encoding_rs::Encoding;
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeBuilderOpts, TreeSink};
use html5ever::{Attribute, LocalName, ParseOpts, QualName, ns};
use laravel_rust_purifier_core::{Purifier, PurifierConfig};
use libfuzzer_sys::fuzz_target;
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::LazyLock;

const DEFAULT_TAGS: &[&str] = &[
    "div", "b", "strong", "i", "em", "u", "a", "ul", "ol", "li", "p", "br", "span", "img",
];
const FORBIDDEN_TAGS: &[&str] = &["script", "style", "svg", "math", "iframe", "object", "embed"];
const DEFAULT_ATTRS: &[&str] = &["href", "title", "style", "src", "alt", "width", "height"];
const DEFAULT_SCHEMES: &[&str] = &["http", "https", "mailto", "ftp", "nntp", "news", "tel"];
const FORBIDDEN_SCHEMES: &[&str] = &["javascript:", "vbscript:", "data:"];
const DEFAULT_CSS_PROPS: &[&str] = &[
    "font",
    "font-size",
    "font-weight",
    "font-style",
    "font-family",
    "text-decoration",
    "padding-left",
    "color",
    "background-color",
    "text-align",
];
const SUPPORTED_ENCODINGS: &[&str] = &["UTF-8", "ISO-8859-1", "Windows-1252", "Shift_JIS", "EUC-JP"];

struct EncodedPurifier {
    label: &'static str,
    encoding: &'static Encoding,
    purifier: Purifier,
}

static PURIFIER: LazyLock<Purifier> = LazyLock::new(|| {
    Purifier::new(Some(PurifierConfig::default())).unwrap_or_else(|err| {
        panic!("default purifier configuration must compile: {err}");
    })
});

static ENCODED_PURIFIERS: LazyLock<Vec<EncodedPurifier>> = LazyLock::new(|| {
    SUPPORTED_ENCODINGS
        .iter()
        .map(|&label| {
            let encoding = Encoding::for_label(label.as_bytes()).unwrap_or_else(|| {
                panic!("WHATWG encoding label {label:?} must resolve in encoding_rs");
            });
            let purifier = Purifier::new(Some(PurifierConfig::default().with_encoding(label)))
                .unwrap_or_else(|err| {
                    panic!("default purifier configuration for {label:?} must compile: {err}");
                });
            EncodedPurifier {
                label,
                encoding,
                purifier,
            }
        })
        .collect()
});

#[derive(Debug)]
struct DomHandle {
    index: usize,
    name: QualName,
}

type Handle = Rc<DomHandle>;

#[derive(Debug)]
enum DomKind {
    Document,
    Doctype,
    Text(StrTendril),
    Comment,
    ProcessingInstruction,
    Element {
        attrs: Vec<Attribute>,
        template: Option<Handle>,
        math_integration: bool,
    },
}

#[derive(Debug)]
struct DomNode {
    handle: Handle,
    kind: DomKind,
    parent: Option<usize>,
    children: Vec<usize>,
}

struct DomSink {
    nodes: RefCell<Vec<DomNode>>,
    document: Handle,
}

fn html_name(local: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(local))
}

impl DomSink {
    fn new() -> Self {
        let document = Rc::new(DomHandle {
            index: 0,
            name: html_name("#document"),
        });
        let root = DomNode {
            handle: document.clone(),
            kind: DomKind::Document,
            parent: None,
            children: Vec::new(),
        };
        Self {
            nodes: RefCell::new(vec![root]),
            document,
        }
    }

    fn add(&self, nodes: &mut Vec<DomNode>, name: QualName, kind: DomKind) -> Handle {
        let handle = Rc::new(DomHandle {
            index: nodes.len(),
            name,
        });
        nodes.push(DomNode {
            handle: handle.clone(),
            kind,
            parent: None,
            children: Vec::new(),
        });
        handle
    }

    fn insert(&self, parent: usize, before: Option<usize>, child: NodeOrText<Handle>) {
        if let NodeOrText::AppendNode(ref handle) = child {
            self.remove_from_parent(handle);
        }
        let mut nodes = self.nodes.borrow_mut();
        let position = before
            .and_then(|before_idx| {
                nodes[parent]
                    .children
                    .iter()
                    .position(|&existing| existing == before_idx)
            })
            .unwrap_or(nodes[parent].children.len());
        let child_idx = match child {
            NodeOrText::AppendNode(handle) => handle.index,
            NodeOrText::AppendText(text) => {
                if let Some(&previous) = position
                    .checked_sub(1)
                    .and_then(|pos| nodes[parent].children.get(pos))
                    && let DomKind::Text(prev_text) = &mut nodes[previous].kind
                {
                    prev_text.push_tendril(&text);
                    return;
                }
                self.add(&mut nodes, html_name("#text"), DomKind::Text(text))
                    .index
            }
        };
        nodes[child_idx].parent = Some(parent);
        nodes[parent].children.insert(position, child_idx);
    }
}

impl TreeSink for DomSink {
    type Handle = Handle;
    type Output = Vec<DomNode>;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Self::Output {
        self.nodes.into_inner()
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> Handle {
        self.document.clone()
    }

    fn elem_name<'a>(&'a self, target: &'a Handle) -> Self::ElemName<'a> {
        &target.name
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Handle {
        let mut nodes = self.nodes.borrow_mut();
        let template = flags
            .template
            .then(|| self.add(&mut nodes, html_name("#document-fragment"), DomKind::Document));
        self.add(
            &mut nodes,
            name,
            DomKind::Element {
                attrs,
                template,
                math_integration: flags.mathml_annotation_xml_integration_point,
            },
        )
    }

    fn create_comment(&self, _: StrTendril) -> Handle {
        self.add(
            &mut self.nodes.borrow_mut(),
            html_name("#comment"),
            DomKind::Comment,
        )
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Handle {
        self.add(
            &mut self.nodes.borrow_mut(),
            html_name("#pi"),
            DomKind::ProcessingInstruction,
        )
    }

    fn append(&self, parent: &Handle, child: NodeOrText<Handle>) {
        self.insert(parent.index, None, child);
    }

    fn append_based_on_parent_node(&self, element: &Handle, previous: &Handle, child: NodeOrText<Handle>) {
        let has_parent = self.nodes.borrow()[element.index].parent.is_some();
        if has_parent {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {
        let mut nodes = self.nodes.borrow_mut();
        let doctype = self.add(&mut nodes, html_name("#doctype"), DomKind::Doctype);
        let idx = doctype.index;
        nodes[idx].parent = Some(0);
        nodes[0].children.push(idx);
    }

    fn get_template_contents(&self, target: &Handle) -> Handle {
        if let DomKind::Element {
            template: Some(template),
            ..
        } = &self.nodes.borrow()[target.index].kind
        {
            return template.clone();
        }
        target.clone()
    }

    fn same_node(&self, a: &Handle, b: &Handle) -> bool {
        Rc::ptr_eq(a, b)
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &Handle, child: NodeOrText<Handle>) {
        let parent = self.nodes.borrow()[sibling.index].parent;
        if let Some(parent) = parent {
            self.insert(parent, Some(sibling.index), child);
        }
    }

    fn add_attrs_if_missing(&self, target: &Handle, new_attrs: Vec<Attribute>) {
        if let DomKind::Element { attrs, .. } = &mut self.nodes.borrow_mut()[target.index].kind {
            for attr in new_attrs {
                if !attrs.iter().any(|existing| existing.name == attr.name) {
                    attrs.push(attr);
                }
            }
        }
    }

    fn remove_from_parent(&self, target: &Handle) {
        let mut nodes = self.nodes.borrow_mut();
        if let Some(parent) = nodes[target.index].parent.take() {
            nodes[parent].children.retain(|&child| child != target.index);
        }
    }

    fn reparent_children(&self, target: &Handle, parent: &Handle) {
        let mut nodes = self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[target.index].children);
        for &child in &children {
            nodes[child].parent = Some(parent.index);
        }
        nodes[parent.index].children.extend(children);
    }

    fn is_mathml_annotation_xml_integration_point(&self, handle: &Handle) -> bool {
        matches!(
            &self.nodes.borrow()[handle.index].kind,
            DomKind::Element {
                math_integration: true,
                ..
            }
        )
    }

    fn allow_declarative_shadow_roots(&self, _: &Handle) -> bool {
        false
    }
}

fn parse_html5_fragment(html: &str, scripting_enabled: bool) -> Vec<DomNode> {
    let opts = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled,
            ..TreeBuilderOpts::default()
        },
        ..ParseOpts::default()
    };
    html5ever::parse_fragment(
        DomSink::new(),
        opts,
        html_name("body"),
        Vec::new(),
        scripting_enabled,
    )
    .one(html)
}

fn allowed_attrs_for_tag(tag: &str) -> &'static [&'static str] {
    match tag {
        "a" => &["href", "title"],
        "p" | "span" => &["style"],
        "img" => &["src", "alt", "width", "height"],
        _ => &[],
    }
}

fn strip_quoted_css_strings(css: &str, cleaned: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut chars = css.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut closed = false;
            while let Some(inner) = chars.next() {
                if inner == '\\' {
                    assert!(
                        chars.next().is_some(),
                        "dangling CSS string escape in style {css:?}: {cleaned}"
                    );
                } else if inner == '"' {
                    closed = true;
                    break;
                }
            }
            assert!(
                closed,
                "unterminated quoted CSS string in style {css:?}: {cleaned}"
            );
            out.push_str("\"\"");
        } else {
            out.push(ch);
        }
    }
    out
}

fn uri_scheme(uri: &str) -> Option<String> {
    let trimmed = uri.trim_matches(|c: char| c.is_ascii_whitespace() || c.is_control());
    let main = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
    let (scheme, _) = main.split_once(':')?;
    if scheme.contains('/') {
        return None;
    }
    Some(scheme.to_ascii_lowercase())
}

fn assert_dom_default_safe(cleaned: &str, nodes: &[DomNode]) {
    assert_eq!(
        nodes[0].children.len(),
        1,
        "HTML5 fragment document root must contain only the synthetic <html> wrapper: {cleaned}"
    );
    let root_idx = nodes[0].children[0];
    let root = &nodes[root_idx];
    assert_eq!(
        root.handle.name.ns,
        ns!(html),
        "fragment root must be in HTML namespace: {cleaned}"
    );
    let root_tag: &str = &root.handle.name.local;
    assert_eq!(
        root_tag, "html",
        "fragment root must be synthetic <html>: {cleaned}"
    );
    match &root.kind {
        DomKind::Element {
            attrs,
            template: None,
            ..
        } => {
            assert!(
                attrs.is_empty(),
                "attributes merged onto synthetic <html> root: {attrs:?} in {cleaned}"
            );
        }
        other => panic!("unexpected fragment root kind {other:?}: {cleaned}"),
    }

    let mut stack: Vec<usize> = root.children.iter().rev().copied().collect();
    while let Some(idx) = stack.pop() {
        let node = &nodes[idx];
        match &node.kind {
            DomKind::Text(_) => {}
            DomKind::Comment => {
                panic!("HTML comment survived default sanitization: {cleaned}");
            }
            DomKind::ProcessingInstruction => {
                panic!("processing instruction survived default sanitization: {cleaned}");
            }
            DomKind::Doctype => {
                panic!("doctype survived default sanitization: {cleaned}");
            }
            DomKind::Document => {
                panic!("unexpected nested document node in default output: {cleaned}");
            }
            DomKind::Element { attrs, template, .. } => {
                let tag: &str = &node.handle.name.local;
                let tag_lower = tag.to_ascii_lowercase();
                assert!(
                    !FORBIDDEN_TAGS.contains(&tag_lower.as_str()),
                    "forbidden element <{tag}> survived in parsed HTML5 DOM: {cleaned}"
                );
                assert_eq!(
                    node.handle.name.ns,
                    ns!(html),
                    "non-HTML namespace element <{tag}> survived in parsed HTML5 DOM: {cleaned}"
                );
                assert!(
                    DEFAULT_TAGS.contains(&tag),
                    "disallowed element <{tag}> survived in parsed HTML5 DOM: {cleaned}"
                );

                for attr in attrs {
                    assert_eq!(
                        attr.name.ns,
                        ns!(),
                        "namespaced attribute {:?} survived on <{tag}>: {cleaned}",
                        attr.name
                    );
                    assert!(
                        attr.name.prefix.is_none(),
                        "prefixed attribute {:?} survived on <{tag}>: {cleaned}",
                        attr.name
                    );
                    let attr_name: &str = &attr.name.local;
                    assert!(
                        !attr_name.to_ascii_lowercase().starts_with("on"),
                        "event handler attribute {attr_name} survived on <{tag}> in parsed HTML5 DOM: {cleaned}"
                    );
                    assert!(
                        DEFAULT_ATTRS.contains(&attr_name),
                        "disallowed attribute {attr_name} survived on <{tag}> in parsed HTML5 DOM: {cleaned}"
                    );
                    assert!(
                        allowed_attrs_for_tag(tag).contains(&attr_name),
                        "attribute {attr_name} is not allowed on <{tag}> under default policy: {cleaned}"
                    );

                    let value: &str = &attr.value;
                    if matches!(attr_name, "href" | "src") {
                        assert!(
                            !value.chars().any(char::is_control),
                            "control character survived in {attr_name} on <{tag}>: {value:?} ({cleaned})"
                        );
                        let browser_normalized: String = value
                            .chars()
                            .filter(|c| !matches!(c, '\t' | '\n' | '\r') && !c.is_control())
                            .collect();
                        for candidate in [value, browser_normalized.as_str()] {
                            let lower = candidate
                                .trim_matches(|c: char| c.is_ascii_whitespace())
                                .to_ascii_lowercase();
                            for forbidden_scheme in FORBIDDEN_SCHEMES {
                                assert!(
                                    !lower.starts_with(forbidden_scheme),
                                    "forbidden URI scheme {forbidden_scheme} survived in {attr_name} on <{tag}>: {value:?} ({cleaned})"
                                );
                            }
                            if let Some(scheme) = uri_scheme(candidate) {
                                assert!(
                                    DEFAULT_SCHEMES.contains(&scheme.as_str()),
                                    "disallowed URI scheme {scheme:?} survived in {attr_name} on <{tag}>: {value:?} ({cleaned})"
                                );
                            }
                        }
                    } else if attr_name == "style" {
                        let unquoted = strip_quoted_css_strings(value, cleaned);
                        let unquoted_lower = unquoted.to_ascii_lowercase();
                        for forbidden in ["url(", "expression(", "@import", "var(", "javascript:"] {
                            assert!(
                                !unquoted_lower.contains(forbidden),
                                "forbidden CSS token {forbidden} survived in style on <{tag}>: {cleaned}"
                            );
                        }
                        for decl in unquoted.split(';').filter(|d| !d.is_empty()) {
                            let Some((prop, _)) = decl.split_once(':') else {
                                panic!("malformed CSS declaration {decl:?} in {cleaned}");
                            };
                            assert!(
                                DEFAULT_CSS_PROPS.contains(&prop),
                                "disallowed CSS property {prop:?} survived on <{tag}>: {cleaned}"
                            );
                        }
                    }
                }

                if let Some(tpl) = template {
                    stack.push(tpl.index);
                }
                stack.extend(node.children.iter().rev().copied());
            }
        }
    }
}

fn assert_default_safe(cleaned: &str) {
    let dom_scripting = parse_html5_fragment(cleaned, true);
    assert_dom_default_safe(cleaned, &dom_scripting);

    let dom_no_scripting = parse_html5_fragment(cleaned, false);
    assert_dom_default_safe(cleaned, &dom_no_scripting);
}

fuzz_target!(|data: &[u8]| {
    let lossy = String::from_utf8_lossy(data);
    if let Ok(cleaned) = PURIFIER.clean(&lossy, None) {
        assert_default_safe(&cleaned);
        let second = PURIFIER.clean(&cleaned, None);
        assert_eq!(second, Ok(cleaned), "default policy cleaning must be idempotent");
    }

    for entry in ENCODED_PURIFIERS.iter() {
        if let Ok(cleaned_bytes) = entry.purifier.clean_bytes(data, None) {
            if entry.label == "UTF-8" {
                assert!(
                    std::str::from_utf8(&cleaned_bytes).is_ok(),
                    "default UTF-8 clean_bytes returned non-UTF-8"
                );
            }
            let Some(decoded) = entry
                .encoding
                .decode_without_bom_handling_and_without_replacement(&cleaned_bytes)
            else {
                panic!(
                    "clean_bytes for encoding {} returned bytes that failed clean WHATWG decoding",
                    entry.label
                );
            };
            assert_default_safe(&decoded);
            let second = entry.purifier.clean_bytes(&cleaned_bytes, None);
            assert_eq!(
                second,
                Ok(cleaned_bytes),
                "default policy clean_bytes must be idempotent for encoding {}",
                entry.label
            );
        }
    }
});

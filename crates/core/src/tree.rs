use html5ever::tokenizer::{TagKind, Token, TokenSink, TokenSinkResult, Tokenizer, TokenizerOpts};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeBuilder, TreeBuilderOpts, TreeSink};
use html5ever::{
    Attribute, LocalName, QualName, TokenizerResult, buffer_queue::BufferQueue, ns, tendril::StrTendril,
};
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug)]
pub(crate) struct Handle {
    pub index: usize,
    pub name: QualName,
}

type Id = Rc<Handle>;

pub(crate) enum Kind {
    Other,
    Text(StrTendril),
    Element {
        attrs: Vec<Attribute>,
        explicit: bool,
        template: Option<Id>,
        math_integration: bool,
    },
}

pub(crate) struct Node {
    pub id: Id,
    pub kind: Kind,
    pub children: Vec<usize>,
    parent: Option<usize>,
}

struct Arena {
    nodes: RefCell<Vec<Node>>,
    start: RefCell<Option<LocalName>>,
    document: Id,
}

impl Arena {
    fn new() -> Self {
        let document = Rc::new(Handle {
            index: 0,
            name: name(""),
        });
        let root = Node {
            id: document.clone(),
            kind: Kind::Other,
            children: Vec::new(),
            parent: None,
        };
        Self {
            nodes: RefCell::new(vec![root]),
            start: RefCell::default(),
            document,
        }
    }

    fn add(&self, name: QualName, kind: Kind) -> Id {
        let mut nodes = self.nodes.borrow_mut();
        let id = Rc::new(Handle {
            index: nodes.len(),
            name,
        });
        nodes.push(Node {
            id: id.clone(),
            kind,
            parent: None,
            children: Vec::new(),
        });
        id
    }

    fn insert(&self, parent: usize, before: Option<usize>, child: NodeOrText<Id>) {
        if let NodeOrText::AppendNode(ref child) = child {
            self.remove_from_parent(child);
        }
        let mut nodes = self.nodes.borrow_mut();
        let position = before
            .and_then(|before| nodes[parent].children.iter().position(|&n| n == before))
            .unwrap_or(nodes[parent].children.len());
        let index = match child {
            NodeOrText::AppendNode(id) => id.index,
            NodeOrText::AppendText(text) => {
                if let Some(&previous) = position
                    .checked_sub(1)
                    .and_then(|i| nodes[parent].children.get(i))
                    && let Kind::Text(previous) = &mut nodes[previous].kind
                {
                    previous.push_tendril(&text);
                    return;
                }
                let index = nodes.len();
                let id = Rc::new(Handle {
                    index,
                    name: name(""),
                });
                nodes.push(Node {
                    id,
                    kind: Kind::Text(text),
                    parent: None,
                    children: Vec::new(),
                });
                index
            }
        };
        nodes[index].parent = Some(parent);
        nodes[parent].children.insert(position, index);
    }
}

fn name(local: &str) -> QualName {
    QualName::new(None, ns!(html), LocalName::from(local))
}

impl TreeSink for Arena {
    type Handle = Id;
    type Output = Vec<Node>;
    type ElemName<'a> = &'a QualName;

    fn finish(self) -> Self::Output {
        self.nodes.into_inner()
    }
    fn parse_error(&self, _: Cow<'static, str>) {}
    fn get_document(&self) -> Id {
        self.document.clone()
    }
    fn elem_name<'a>(&'a self, target: &'a Id) -> Self::ElemName<'a> {
        &target.name
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, flags: ElementFlags) -> Id {
        let template = flags.template.then(|| self.add(self::name(""), Kind::Other));
        let explicit = {
            let mut start = self.start.borrow_mut();
            if start.as_ref() == Some(&name.local) {
                start.take();
                true
            } else {
                false
            }
        };
        self.add(
            name,
            Kind::Element {
                attrs,
                explicit,
                template,
                math_integration: flags.mathml_annotation_xml_integration_point,
            },
        )
    }

    fn create_comment(&self, _: StrTendril) -> Id {
        self.add(name(""), Kind::Other)
    }
    fn create_pi(&self, _: StrTendril, _: StrTendril) -> Id {
        self.add(name(""), Kind::Other)
    }
    fn append(&self, parent: &Id, child: NodeOrText<Id>) {
        self.insert(parent.index, None, child);
    }
    fn append_based_on_parent_node(&self, element: &Id, previous: &Id, child: NodeOrText<Id>) {
        if self.nodes.borrow()[element.index].parent.is_some() {
            self.append_before_sibling(element, child);
        } else {
            self.append(previous, child);
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}
    fn get_template_contents(&self, target: &Id) -> Id {
        if let Kind::Element {
            template: Some(template),
            ..
        } = &self.nodes.borrow()[target.index].kind
        {
            return template.clone();
        }
        target.clone()
    }
    fn same_node(&self, a: &Id, b: &Id) -> bool {
        a.index == b.index
    }
    fn set_quirks_mode(&self, _: QuirksMode) {}
    fn append_before_sibling(&self, sibling: &Id, child: NodeOrText<Id>) {
        let parent = self.nodes.borrow()[sibling.index].parent;
        if let Some(parent) = parent {
            self.insert(parent, Some(sibling.index), child);
        }
    }
    fn add_attrs_if_missing(&self, target: &Id, new_attrs: Vec<Attribute>) {
        if let Kind::Element { attrs, .. } = &mut self.nodes.borrow_mut()[target.index].kind {
            for attr in new_attrs {
                if !attrs.iter().any(|a| a.name == attr.name) {
                    attrs.push(attr);
                }
            }
        }
    }
    fn remove_from_parent(&self, target: &Id) {
        let mut nodes = self.nodes.borrow_mut();
        if let Some(parent) = nodes[target.index].parent.take() {
            nodes[parent].children.retain(|&child| child != target.index);
        }
    }
    fn reparent_children(&self, target: &Id, parent: &Id) {
        let mut nodes = self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[target.index].children);
        for &child in &children {
            nodes[child].parent = Some(parent.index);
        }
        nodes[parent.index].children.extend(children);
    }
    fn is_mathml_annotation_xml_integration_point(&self, handle: &Id) -> bool {
        matches!(
            &self.nodes.borrow()[handle.index].kind,
            Kind::Element {
                math_integration: true,
                ..
            }
        )
    }
    fn allow_declarative_shadow_roots(&self, _: &Id) -> bool {
        false
    }
}

// Record source start tags without changing the tokenizer's state machine. This
// distinguishes an explicit table body from an implied one and source formatting
// from formatting reconstructed by the tree builder after a mismatched end tag.
struct SourceTags(TreeBuilder<Id, Arena>);

impl TokenSink for SourceTags {
    type Handle = Id;
    fn process_token(&self, token: Token, line: u64) -> TokenSinkResult<Id> {
        *self.0.sink.start.borrow_mut() = match &token {
            Token::TagToken(tag) if tag.kind == TagKind::StartTag => Some(tag.name.clone()),
            _ => None,
        };
        self.0.process_token(token, line)
    }
    fn end(&self) {
        self.0.end();
    }
    fn adjusted_current_node_present_but_not_in_html_namespace(&self) -> bool {
        self.0.adjusted_current_node_present_but_not_in_html_namespace()
    }
}

pub(crate) fn parse(input: &str) -> Vec<Node> {
    let sink = Arena::new();
    let context = html5ever::tree_builder::create_element(&sink, name("body"), Vec::new());
    let tree = TreeBuilder::new_for_fragment(sink, context, None, TreeBuilderOpts::default());
    let tokenizer = Tokenizer::new(SourceTags(tree), TokenizerOpts::default());
    let buffer = BufferQueue::default();
    buffer.push_back(input.into());
    while !matches!(tokenizer.feed(&buffer), TokenizerResult::Done) {}
    tokenizer.end();
    tokenizer.sink.0.sink.finish()
}

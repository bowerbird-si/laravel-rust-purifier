# 0001. Sanitize HTML5 fragments before serializing them

The core parses in an HTML body context with html5ever. The tree sink keeps
parent and child links as arena indices, so building, walking and dropping
the tree do not require recursive DOM ownership. The tokenizer adapter records
source tag names without changing the HTML parser's token stream. This lets
serialization omit implicit table bodies and reconstructed emphasis where
the fixtures distinguish them from explicit markup.

After parsing, the core applies a fixed set of eligible tag and attribute
definitions and then applies policy restrictions. CSS is pulled from a
cssparser declaration stream and rebuilt from a small set of property
grammars. URIs are validated as RFC 3986 references, with a stricter
authority grammar for browser interpretation. Frames require an absolute
HTTP(S) or network-path URI and a positive, anchored regex match. The
parser does not fetch links or resolve redirects. Only byte-stable output
is returned. Input and output have byte limits, markup has a token
budget, traversal has a depth limit, and convergence has a pass limit.

Two frozen scalar observations conflict with the requested security
boundary. Keep the fixtures unchanged and assert both the PHP observation
and the native result:

- Disabled iframe and object subtrees are discarded, including fallback text.
- An explicit URI scheme list is exact. The HTTPS-only fixture allows HTTP
  in PHP but does not in Rust. This is a scheme restriction, not an origin
  restriction. Relative references remain eligible.

The provider's singleton, alias and advertised service name are tested
against the PHP observations. Publishing a PHP config file and creating
a definition-cache directory have no native side effects. Definitions
are immutable in-memory policy data. The Rust API deliberately does not
execute PHP custom validator classes or accept its content model grammar.

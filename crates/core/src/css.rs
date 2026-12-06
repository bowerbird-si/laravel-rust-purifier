use crate::Policy;
use cssparser::{
    AtRuleParser, CowRcStr, DeclarationParser, ParseError, Parser, ParserState, QualifiedRuleParser,
    RuleBodyItemParser, RuleBodyParser, Token, color, serialize_string,
};

pub(crate) fn sanitize(input: &str, policy: &Policy) -> Option<String> {
    if input.len() > 16 * 1024 {
        return None;
    }
    let mut parser = Parser::new(input);
    let mut declarations = Declarations(policy);
    let mut output = String::new();
    for (name, value) in RuleBodyParser::new(&mut parser, &mut declarations).flatten() {
        output.push_str(&name);
        output.push(':');
        output.push_str(&value);
        output.push(';');
    }
    (!output.is_empty()).then_some(output)
}

struct Declarations<'a>(&'a Policy);
type Decl = (String, String);

impl<'i> DeclarationParser<'i> for Declarations<'_> {
    type Declaration = Decl;
    type Error = ();

    fn parse_value(
        &mut self,
        name: CowRcStr<'i>,
        input: &mut Parser<'i>,
        _: &ParserState,
    ) -> Result<Decl, ParseError<()>> {
        let name = name.to_ascii_lowercase();
        if self.0.css.as_ref().is_some_and(|css| !css.contains(&name)) {
            return Err(ParseError::custom(()));
        }
        let mut tokens = Vec::new();
        while !input.is_exhausted() {
            if tokens.len() == 64 {
                return Err(ParseError::custom(()));
            }
            let token = input.next()?.clone();
            // The token whitelist is intentionally not an AST walk. An unknown
            // function or block invalidates the entire declaration.
            match token {
                Token::Ident(_)
                | Token::QuotedString(_)
                | Token::IDHash(_)
                | Token::Hash(_)
                | Token::Dimension { .. }
                | Token::Number { .. }
                | Token::Percentage { .. }
                | Token::Comma
                | Token::Delim('/') => tokens.push(token),
                _ => return Err(ParseError::custom(())),
            }
        }
        let value = property(&name, &tokens).ok_or_else(|| ParseError::custom(()))?;
        Ok((name, value))
    }
}
impl AtRuleParser<'_> for Declarations<'_> {
    type Prelude = ();
    type AtRule = Decl;
    type Error = ();
}
impl QualifiedRuleParser<'_> for Declarations<'_> {
    type Prelude = ();
    type QualifiedRule = Decl;
    type Error = ();
}
impl RuleBodyItemParser<'_, Decl, ()> for Declarations<'_> {
    fn parse_declarations(&self) -> bool {
        true
    }
    fn parse_qualified(&self) -> bool {
        false
    }
}

fn property(name: &str, tokens: &[Token<'_>]) -> Option<String> {
    match (name, tokens) {
        ("color" | "background-color", [token]) => colour(token),
        ("font-weight", [token]) => weight(token),
        ("font-style", [token]) => keyword(token, &["normal", "italic", "oblique"]),
        ("font-size", [token]) => font_size(token),
        ("font-family", tokens) => family(tokens),
        ("font", tokens) => font(tokens),
        ("text-align", [token]) => keyword(token, &["left", "right", "center", "justify", "start", "end"]),
        ("text-decoration", [token]) if keyword(token, &["none"]).is_some() => Some("none".into()),
        ("text-decoration", tokens) if (1..=4).contains(&tokens.len()) => {
            let mut list = Vec::new();
            for token in tokens {
                let item = keyword(token, &["underline", "overline", "line-through"])?;
                if list.contains(&item) {
                    return None;
                }
                list.push(item);
            }
            Some(list.join(" "))
        }
        ("padding-left", [token]) => length(token),
        _ => None,
    }
}

fn colour(token: &Token<'_>) -> Option<String> {
    match token {
        Token::Ident(name) => {
            let name = name.to_ascii_lowercase();
            if matches!(name.as_str(), "transparent" | "currentcolor") {
                return Some(name);
            }
            let (r, g, b) = color::parse_named_color(&name).ok()?;
            Some(format!("#{r:02X}{g:02X}{b:02X}"))
        }
        Token::Hash(hash) | Token::IDHash(hash) => {
            let (r, g, b, alpha) = color::parse_hash_color(hash.as_bytes()).ok()?;
            if alpha == 1.0 {
                Some(format!("#{r:02X}{g:02X}{b:02X}"))
            } else {
                let a = (alpha * 255.0).round() as u8;
                Some(format!("#{r:02X}{g:02X}{b:02X}{a:02X}"))
            }
        }
        _ => None,
    }
}

fn keyword(token: &Token<'_>, known: &[&str]) -> Option<String> {
    if let Token::Ident(value) = token {
        let value = value.to_ascii_lowercase();
        known.contains(&value.as_str()).then_some(value)
    } else {
        None
    }
}

fn length(token: &Token<'_>) -> Option<String> {
    match token {
        Token::Dimension { value, unit, .. } if (0.0..=1000.0).contains(value) => {
            let unit = unit.to_ascii_lowercase();
            ["px", "em", "rem", "pt", "pc", "ex", "ch", "in", "cm", "mm"]
                .contains(&unit.as_str())
                .then(|| format!("{value}{unit}"))
        }
        Token::Percentage { unit_value, .. } if (0.0..=10.0).contains(unit_value) => {
            Some(format!("{}%", rounded_percent(*unit_value)))
        }
        Token::Number { value, .. } if *value == 0.0 => Some("0".into()),
        _ => None,
    }
}

fn rounded_percent(fraction: f32) -> f64 {
    (f64::from(fraction) * 100_000.0).round() / 1000.0
}

fn font_size(token: &Token<'_>) -> Option<String> {
    length(token).or_else(|| {
        keyword(
            token,
            &[
                "xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "smaller", "larger",
            ],
        )
    })
}

fn weight(token: &Token<'_>) -> Option<String> {
    match token {
        Token::Number {
            int_value: Some(value),
            ..
        } if (100..=900).contains(value) && value % 100 == 0 => Some(value.to_string()),
        _ => keyword(token, &["normal", "bold", "bolder", "lighter"]),
    }
}

fn family(tokens: &[Token<'_>]) -> Option<String> {
    if tokens.is_empty() {
        return None;
    }
    let mut families = Vec::new();
    for group in tokens.split(|token| matches!(token, Token::Comma)) {
        let mut text = String::new();
        match group {
            [Token::QuotedString(value)] if !value.is_empty() && !value.chars().any(char::is_control) => {
                serialize_string(value, &mut text).ok()?;
            }
            [] => return None,
            group => {
                for token in group {
                    let Token::Ident(value) = token else {
                        return None;
                    };
                    if !value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                        || !value.starts_with(|c: char| c.is_ascii_alphabetic())
                    {
                        return None;
                    }
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text.push_str(value);
                }
            }
        }
        families.push(text);
    }
    Some(families.join(","))
}

fn font(tokens: &[Token<'_>]) -> Option<String> {
    let (index, size) = tokens
        .iter()
        .enumerate()
        .find_map(|(i, token)| Some((i, font_size(token)?)))?;
    let mut prefix = Vec::new();
    let mut seen_style = false;
    let mut seen_weight = false;
    for token in &tokens[..index] {
        if let Some(style) = keyword(token, &["normal", "italic", "oblique"])
            && !seen_style
        {
            seen_style = true;
            prefix.push(style);
        } else if let Some(weight) = weight(token)
            && !seen_weight
        {
            seen_weight = true;
            prefix.push(weight);
        } else {
            return None;
        }
    }
    prefix.push(size);
    let tail = &tokens[index + 1..];
    let family_tokens = if let [Token::Delim('/'), line_height, rest @ ..] = tail {
        let height = length(line_height).or_else(|| match line_height {
            Token::Number { value, .. } if (0.0..=10.0).contains(value) => Some(value.to_string()),
            _ => keyword(line_height, &["normal"]),
        })?;
        let size = prefix.last_mut()?;
        size.push('/');
        size.push_str(&height);
        rest
    } else {
        tail
    };
    prefix.push(family(family_tokens)?);
    Some(prefix.join(" "))
}

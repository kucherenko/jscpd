use cpd_tokenizer::tokenizer::{Mode, TokenizeOptions, tokenize_to_detection};

fn words<'a>(format: &str, source: &'a str) -> Vec<&'a str> {
    tokenize_to_detection(format, source, &TokenizeOptions::new(Mode::Weak))
        .into_iter()
        .map(|token| &source[token.range[0]..token.range[1]])
        .collect()
}

#[test]
fn an_unquoted_css_url_keeps_its_address_and_following_declarations() {
    for format in ["css", "scss", "less"] {
        for address in ["https://example.com/logo.png", "https://example.com/*.png"] {
            let source = format!("a {{ background: url({address}); color: red; }}");
            let tokens = words(format, &source);
            assert!(tokens.contains(&"example"), "{format}: {tokens:?}");
            assert!(tokens.contains(&"red"), "{format}: {tokens:?}");
            assert_eq!(tokens.last(), Some(&"}"), "{format}");
        }
    }
}

#[test]
fn protocol_relative_urls_are_code_and_block_comments_stay_comments() {
    let source = "a { background: url(//example.com/logo.png); /* hidden */ color: red; }";
    let tokens = words("css", source);
    assert!(tokens.contains(&"example"), "{tokens:?}");
    assert!(tokens.contains(&"red"), "{tokens:?}");
    assert!(!tokens.contains(&"hidden"), "{tokens:?}");
}

#[test]
fn scss_and_less_still_allow_line_comments() {
    for format in ["scss", "less"] {
        let tokens = words(format, "a { color: red; } // hidden\nb { color: blue; }");
        assert!(!tokens.contains(&"hidden"));
        assert!(tokens.contains(&"blue"));
    }
}

use herdr_preview::config::{parse_config, BrowseKeys, Config};

#[test]
fn empty_config_is_default_without_notice() {
    assert_eq!(parse_config(""), (Config::default(), None));
    assert_eq!(Config::default().browse_keys, BrowseKeys::Jump);
}

#[test]
fn browse_keys_values() {
    assert_eq!(
        parse_config("browse_keys = \"vim\"").0.browse_keys,
        BrowseKeys::Vim
    );
    assert_eq!(parse_config("browse_keys = \"vim\"").1, None);
    assert_eq!(
        parse_config("browse_keys = \"jump\""),
        (Config::default(), None)
    );
}

#[test]
fn unrelated_keys_are_ignored_silently() {
    assert_eq!(parse_config("foo = 1"), (Config::default(), None));
}

#[test]
fn unknown_browse_keys_value_falls_back_with_notice() {
    let (config, notice) = parse_config("browse_keys = \"emacs\"");
    assert_eq!(config.browse_keys, BrowseKeys::Jump);
    assert!(notice.unwrap().contains("emacs"));
}

#[test]
fn non_string_browse_keys_falls_back_with_notice() {
    let (config, notice) = parse_config("browse_keys = 3");
    assert_eq!(config.browse_keys, BrowseKeys::Jump);
    assert!(notice.is_some());
}

#[test]
fn invalid_toml_falls_back_with_notice() {
    let (config, notice) = parse_config("not toml [[");
    assert_eq!(config, Config::default());
    assert!(notice.unwrap().starts_with("config:"));
}

#[test]
fn hint_lines_integer_and_wrong_type() {
    assert_eq!(
        parse_config("hint_lines = 500"),
        (
            Config {
                hint_lines: Some(500),
                ..Config::default()
            },
            None
        )
    );
    assert_eq!(
        parse_config("hint_lines = \"lots\""),
        (Config::default(), None)
    );
}

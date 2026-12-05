use herdr_preview::browse::{
    click_command, jump_matches, map_browse_key, parse_browse_input, render_browse, BrowseCommand,
    BrowseKey, BrowseOutcome, BrowseRow, BrowseState,
};
use herdr_preview::config::BrowseKeys;
use std::fs;
use std::os::unix::fs::{self as unix_fs, PermissionsExt};
use std::path::PathBuf;

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "herdr-preview-browse-{}-{}",
        std::process::id(),
        name
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // macOS temp_dir is `/var/folders/...`; canonicalize is `/private/var/...`.
    dir.canonicalize().unwrap_or(dir)
}

#[test]
fn lists_parent_dirs_then_files_case_insensitive_including_dots() {
    let root = fixture("sort");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("README.md"), "x\n").unwrap();
    fs::write(root.join(".hidden"), "x\n").unwrap();
    fs::write(root.join("Zed.txt"), "x\n").unwrap();
    fs::write(root.join("alpha.txt"), "x\n").unwrap();

    let state = BrowseState::open(&root);
    let names: Vec<String> = state.rows.iter().map(|r| r.display_name()).collect();
    assert_eq!(names[0], "..");
    let children = &names[1..];
    assert_eq!(
        children,
        &[
            ".git/".to_string(),
            "docs/".to_string(),
            ".hidden".to_string(),
            "alpha.txt".to_string(),
            "README.md".to_string(),
            "Zed.txt".to_string(),
        ]
    );
}

#[test]
fn lists_symlink_to_file_and_symlink_to_dir() {
    let root = fixture("symlinks");
    fs::create_dir_all(root.join("realdir")).unwrap();
    fs::write(root.join("realfile.txt"), "x\n").unwrap();
    unix_fs::symlink(root.join("realdir"), root.join("linkdir")).unwrap();
    unix_fs::symlink(root.join("realfile.txt"), root.join("linkfile")).unwrap();

    let state = BrowseState::open(&root);
    assert!(
        state
            .rows
            .iter()
            .any(|r| matches!(r, BrowseRow::Dir { name, .. } if name == "linkdir")),
        "symlink-to-dir should list as Dir, got {:?}",
        state.rows
    );
    assert!(
        state
            .rows
            .iter()
            .any(|r| matches!(r, BrowseRow::File { name, .. } if name == "linkfile")),
        "symlink-to-file should list as File, got {:?}",
        state.rows
    );
}

#[test]
fn empty_directory_shows_parent_and_placeholder() {
    let root = fixture("empty-parent");
    let empty = root.join("empty");
    fs::create_dir_all(&empty).unwrap();
    let state = BrowseState::open(&empty);
    assert!(matches!(state.rows[0], BrowseRow::Parent { .. }));
    assert!(matches!(state.rows[1], BrowseRow::EmptyPlaceholder));
    assert_eq!(state.rows[1].display_name(), "(empty)");
    assert!(!state.rows[1].is_activatable());
}

#[test]
fn drill_in_and_parent_walk() {
    let root = fixture("walk");
    fs::create_dir_all(root.join("docs/sub")).unwrap();
    fs::write(root.join("docs/plan.md"), "#\n").unwrap();
    let mut state = BrowseState::open(&root);
    let docs = state
        .rows
        .iter()
        .position(|r| matches!(r, BrowseRow::Dir { name, .. } if name == "docs"))
        .unwrap();
    state.selected = docs;
    assert_eq!(
        state.apply(BrowseCommand::Activate, 10),
        BrowseOutcome::Continue
    );
    assert_eq!(state.cwd, root.join("docs"));
    assert!(state
        .rows
        .iter()
        .any(|r| matches!(r, BrowseRow::File { name, .. } if name == "plan.md")));
    assert_eq!(
        state.apply(BrowseCommand::GoParent, 10),
        BrowseOutcome::Continue
    );
    assert_eq!(state.cwd, root);
}

#[test]
fn activate_file_returns_open_file() {
    let root = fixture("file");
    fs::write(root.join("a.rs"), "fn main() {}\n").unwrap();
    let mut state = BrowseState::open(&root);
    let idx = state
        .rows
        .iter()
        .position(|r| matches!(r, BrowseRow::File { name, .. } if name == "a.rs"))
        .unwrap();
    state.selected = idx;
    match state.apply(BrowseCommand::Activate, 10) {
        BrowseOutcome::OpenFile { path } => assert_eq!(path, root.join("a.rs")),
        other => panic!("expected OpenFile, got {other:?}"),
    }
}

#[test]
fn unreadable_dir_keeps_previous_listing() {
    let root = fixture("unreadable");
    fs::create_dir_all(root.join("ok")).unwrap();
    let blocked = root.join("secret");
    fs::create_dir_all(&blocked).unwrap();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    let mut state = BrowseState::open(&root);
    let before = state.rows.clone();
    let idx = state
        .rows
        .iter()
        .position(|r| matches!(r, BrowseRow::Dir { name, .. } if name == "secret"))
        .unwrap();
    state.selected = idx;
    assert_eq!(
        state.apply(BrowseCommand::Activate, 10),
        BrowseOutcome::Continue
    );
    assert_eq!(state.rows, before);
    assert_eq!(state.notice.as_deref(), Some("cannot read directory"));
    let _ = fs::set_permissions(&blocked, fs::Permissions::from_mode(0o755));
}

#[test]
fn move_and_scroll_keep_selection_visible() {
    let root = fixture("scroll");
    for i in 0..20 {
        fs::write(root.join(format!("f{i:02}.txt")), "x\n").unwrap();
    }
    let mut state = BrowseState::open(&root);
    for _ in 0..10 {
        state.apply(BrowseCommand::MoveDown, 5);
    }
    assert!(state.selected >= state.scroll);
    assert!(state.selected < state.scroll + 5);
}

#[test]
fn render_shows_path_parent_dirs_files_and_legend() {
    let root = fixture("render");
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("a.rs"), "x\n").unwrap();
    let state = BrowseState::open(&root);
    let out = render_browse(&state, 8, 80);
    assert!(out.contains(&root.display().to_string()) || out.contains("browse-"));
    assert!(out.contains(".."));
    assert!(out.contains("docs/"));
    assert!(out.contains("a.rs"));
    assert!(out.contains("browse ·"));
}

#[test]
fn map_keys_vim_mode() {
    let vim = |key| map_browse_key(key, BrowseKeys::Vim, false);
    assert_eq!(vim(BrowseKey::Char('k')), Some(BrowseCommand::MoveUp));
    assert_eq!(vim(BrowseKey::Up), Some(BrowseCommand::MoveUp));
    assert_eq!(vim(BrowseKey::Char('j')), Some(BrowseCommand::MoveDown));
    assert_eq!(vim(BrowseKey::Down), Some(BrowseCommand::MoveDown));
    assert_eq!(vim(BrowseKey::Char('h')), Some(BrowseCommand::GoParent));
    assert_eq!(vim(BrowseKey::Left), Some(BrowseCommand::GoParent));
    assert_eq!(vim(BrowseKey::Char('l')), Some(BrowseCommand::EnterDir));
    assert_eq!(vim(BrowseKey::Right), Some(BrowseCommand::EnterDir));
    assert_eq!(vim(BrowseKey::Enter), Some(BrowseCommand::Activate));
    assert_eq!(vim(BrowseKey::Char('q')), Some(BrowseCommand::Dismiss));
    assert_eq!(vim(BrowseKey::Esc), Some(BrowseCommand::Dismiss));
    assert_eq!(vim(BrowseKey::MouseWheelUp), Some(BrowseCommand::ScrollUp));
    assert_eq!(
        vim(BrowseKey::MouseWheelDown),
        Some(BrowseCommand::ScrollDown)
    );
    assert_eq!(vim(BrowseKey::Char('x')), None);
    assert_eq!(vim(BrowseKey::Backspace), None);
}

#[test]
fn map_keys_jump_mode() {
    let jump = |key| map_browse_key(key, BrowseKeys::Jump, false);
    assert_eq!(
        jump(BrowseKey::Char('q')),
        Some(BrowseCommand::TypeChar('q'))
    );
    assert_eq!(
        jump(BrowseKey::Char('j')),
        Some(BrowseCommand::TypeChar('j'))
    );
    assert_eq!(
        jump(BrowseKey::Char('ж')),
        Some(BrowseCommand::TypeChar('ж'))
    );
    assert_eq!(jump(BrowseKey::Backspace), Some(BrowseCommand::Backspace));
    assert_eq!(jump(BrowseKey::Esc), Some(BrowseCommand::Dismiss));
    assert_eq!(
        map_browse_key(BrowseKey::Esc, BrowseKeys::Jump, true),
        Some(BrowseCommand::ClearQuery)
    );
    assert_eq!(jump(BrowseKey::Up), Some(BrowseCommand::MoveUp));
    assert_eq!(jump(BrowseKey::Down), Some(BrowseCommand::MoveDown));
    assert_eq!(jump(BrowseKey::Left), Some(BrowseCommand::GoParent));
    assert_eq!(jump(BrowseKey::Right), Some(BrowseCommand::EnterDir));
    assert_eq!(jump(BrowseKey::Enter), Some(BrowseCommand::Activate));
    assert_eq!(jump(BrowseKey::MouseWheelUp), Some(BrowseCommand::ScrollUp));
    assert_eq!(
        jump(BrowseKey::MouseWheelDown),
        Some(BrowseCommand::ScrollDown)
    );
}

#[test]
fn parse_arrows_and_sgr_mouse() {
    assert_eq!(parse_browse_input(&[b'j']), Some(BrowseKey::Char('j')));
    assert_eq!(parse_browse_input(&[0x0d]), Some(BrowseKey::Enter));
    assert_eq!(parse_browse_input(&[0x1b]), Some(BrowseKey::Esc));
    assert_eq!(parse_browse_input(b"\x1b[A"), Some(BrowseKey::Up));
    assert_eq!(parse_browse_input(b"\x1b[B"), Some(BrowseKey::Down));
    assert_eq!(parse_browse_input(b"\x1b[C"), Some(BrowseKey::Right));
    assert_eq!(parse_browse_input(b"\x1b[D"), Some(BrowseKey::Left));
    assert_eq!(
        parse_browse_input(b"\x1b[<0;1;3M"),
        Some(BrowseKey::MouseClick { row: 2, col: 0 })
    );
    assert_eq!(
        parse_browse_input(b"\x1b[<64;1;1M"),
        Some(BrowseKey::MouseWheelUp)
    );
    assert_eq!(
        parse_browse_input(b"\x1b[<65;1;1M"),
        Some(BrowseKey::MouseWheelDown)
    );
}

#[test]
fn parse_concatenated_sgr_wheel_burst_yields_first_event() {
    let burst = b"\x1b[<64;1;1M\x1b[<64;1;1M\x1b[<65;1;1M";
    assert_eq!(parse_browse_input(burst), Some(BrowseKey::MouseWheelUp));
}

#[test]
fn click_on_list_row_selects_index() {
    let root = fixture("click");
    fs::write(root.join("a.rs"), "x\n").unwrap();
    let state = BrowseState::open(&root);
    // row 0 header; row 1 is `..` (index 0); next child starts at row 2
    assert_eq!(click_command(&state, 0, 8), None);
    assert_eq!(click_command(&state, 7, 8), None);
    assert_eq!(
        click_command(&state, 1, 8),
        Some(BrowseCommand::SelectIndex(0))
    );
}

#[test]
fn manifest_declares_browse_pane() {
    let manifest = std::fs::read_to_string("herdr-plugin.toml").unwrap();
    assert!(manifest.contains("id = \"browse\""));
    assert!(!manifest.contains("[[link_handlers]]"));
}

#[test]
fn parse_backspace_and_utf8_chars() {
    assert_eq!(parse_browse_input(&[0x7f]), Some(BrowseKey::Backspace));
    assert_eq!(parse_browse_input(&[0x08]), Some(BrowseKey::Backspace));
    assert_eq!(
        parse_browse_input("ж".as_bytes()),
        Some(BrowseKey::Char('ж'))
    );
    assert_eq!(
        parse_browse_input("é".as_bytes()),
        Some(BrowseKey::Char('é'))
    );
    assert_eq!(parse_browse_input(&[0x01]), None);
}

fn jump_fixture(name: &str) -> PathBuf {
    let root = fixture(name);
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("README.md"), "x\n").unwrap();
    fs::write(root.join("notes.md"), "x\n").unwrap();
    fs::write(root.join("Readme-old.txt"), "x\n").unwrap();
    root
}

fn index_of(state: &BrowseState, display: &str) -> usize {
    state
        .rows
        .iter()
        .position(|r| r.display_name() == display)
        .unwrap()
}

#[test]
fn jump_matches_prefix_set_else_substring_set_case_insensitive() {
    let state = BrowseState::open(&jump_fixture("jump-target"));
    let rows = &state.rows;
    // `Readme-old.txt` sorts before `README.md` (`-` < `.`).
    assert_eq!(
        jump_matches(rows, "re"),
        vec![
            index_of(&state, "Readme-old.txt"),
            index_of(&state, "README.md")
        ]
    );
    assert_eq!(
        jump_matches(rows, "me.md"),
        vec![index_of(&state, "README.md")]
    );
    assert_eq!(jump_matches(rows, "DOCS"), vec![index_of(&state, "docs/")]);
    assert!(jump_matches(rows, "docs/").is_empty());
    assert!(jump_matches(rows, "").is_empty());
}

#[test]
fn jump_matches_never_include_parent_or_placeholder() {
    let rows = vec![
        BrowseRow::Parent {
            path: PathBuf::from("/"),
        },
        BrowseRow::EmptyPlaceholder,
    ];
    assert!(jump_matches(&rows, ".").is_empty());
    assert!(jump_matches(&rows, "empty").is_empty());
}

#[test]
fn typing_builds_query_and_jumps() {
    let mut state = BrowseState::open(&jump_fixture("jump-type"));
    let notes = index_of(&state, "notes.md");
    state.apply(BrowseCommand::TypeChar('n'), 10);
    state.apply(BrowseCommand::TypeChar('o'), 10);
    assert_eq!(state.query, "no");
    assert_eq!(state.selected, notes);
    state.apply(BrowseCommand::Backspace, 10);
    assert_eq!(state.query, "n");
    assert_eq!(state.selected, notes);
    state.apply(BrowseCommand::TypeChar('z'), 10);
    assert!(state.no_match);
    assert_eq!(state.selected, notes);
    state.apply(BrowseCommand::Backspace, 10);
    assert!(!state.no_match);
    state.apply(BrowseCommand::ClearQuery, 10);
    assert!(state.query.is_empty());
    assert!(!state.no_match);
}

#[test]
fn typing_in_empty_directory_reports_no_match() {
    let mut state = BrowseState::open(&fixture("jump-empty"));
    state.apply(BrowseCommand::TypeChar('.'), 10);
    assert!(state.no_match);
    assert_eq!(state.selected, 0);
}

#[test]
fn arrows_cycle_through_matches_and_keep_query() {
    let mut state = BrowseState::open(&jump_fixture("jump-cycle"));
    let old = index_of(&state, "Readme-old.txt");
    let readme = index_of(&state, "README.md");
    state.apply(BrowseCommand::TypeChar('r'), 10);
    state.apply(BrowseCommand::TypeChar('e'), 10);
    assert_eq!(state.selected, old);
    state.apply(BrowseCommand::MoveDown, 10);
    assert_eq!(state.selected, readme);
    assert_eq!(state.query, "re");
    state.apply(BrowseCommand::MoveDown, 10);
    assert_eq!(state.selected, old, "wraps to first match");
    state.apply(BrowseCommand::MoveUp, 10);
    assert_eq!(state.selected, readme, "wraps to last match");
    assert_eq!(state.query, "re");
}

#[test]
fn refining_query_keeps_current_row_when_it_still_matches() {
    let root = fixture("jump-refine");
    for name in ["sync.md", "syslog.txt", "system.md"] {
        fs::write(root.join(name), "x\n").unwrap();
    }
    let mut state = BrowseState::open(&root);
    let syslog = index_of(&state, "syslog.txt");
    let system = index_of(&state, "system.md");
    // s, y, DOWN, s → stays on the row the user moved to.
    for c in ['s', 'y'] {
        state.apply(BrowseCommand::TypeChar(c), 10);
    }
    state.apply(BrowseCommand::MoveDown, 10);
    assert_eq!(state.selected, syslog);
    state.apply(BrowseCommand::TypeChar('s'), 10);
    assert_eq!(state.query, "sys");
    assert_eq!(state.selected, syslog);
    // From `sync.md`, `sys` moves forward to the next match.
    let mut state = BrowseState::open(&root);
    for c in ['s', 'y', 's'] {
        state.apply(BrowseCommand::TypeChar(c), 10);
    }
    assert_eq!(state.selected, syslog);
    state.apply(BrowseCommand::TypeChar('t'), 10);
    assert_eq!(state.selected, system);
}

#[test]
fn folder_changes_and_clicks_reset_query_arrows_and_scroll_keep_it() {
    let root = jump_fixture("jump-reset");
    let typed = |state: &mut BrowseState| {
        state.apply(BrowseCommand::TypeChar('d'), 10);
        assert_eq!(state.query, "d");
    };
    for cmd in [BrowseCommand::GoParent, BrowseCommand::SelectIndex(2)] {
        let mut state = BrowseState::open(&root);
        typed(&mut state);
        state.apply(cmd.clone(), 10);
        assert!(state.query.is_empty(), "{cmd:?} must reset query");
        assert!(!state.no_match);
    }
    // `d` jumps to `docs/`, so EnterDir / Activate enter it.
    for cmd in [BrowseCommand::EnterDir, BrowseCommand::Activate] {
        let mut state = BrowseState::open(&root);
        typed(&mut state);
        state.apply(cmd.clone(), 10);
        assert!(state.cwd.ends_with("docs"));
        assert!(state.query.is_empty(), "{cmd:?} must reset query");
    }
    for cmd in [
        BrowseCommand::MoveDown,
        BrowseCommand::MoveUp,
        BrowseCommand::ScrollDown,
    ] {
        let mut state = BrowseState::open(&root);
        typed(&mut state);
        state.apply(cmd.clone(), 2);
        assert_eq!(state.query, "d", "{cmd:?} must keep query");
    }
}

#[test]
fn jump_scrolls_target_into_view() {
    let root = fixture("jump-scroll");
    for i in 0..30 {
        fs::write(root.join(format!("f{i:02}.txt")), "x\n").unwrap();
    }
    fs::write(root.join("zz.txt"), "x\n").unwrap();
    let mut state = BrowseState::open(&root);
    state.apply(BrowseCommand::TypeChar('z'), 5);
    assert_eq!(state.selected, index_of(&state, "zz.txt"));
    assert!(state.selected >= state.scroll && state.selected < state.scroll + 5);
}

#[test]
fn render_footer_per_mode_and_query() {
    let root = jump_fixture("jump-render");
    let mut state = BrowseState::open(&root);
    assert!(render_browse(&state, 10, 120).contains("type to jump"));
    state.apply(BrowseCommand::TypeChar('n'), 10);
    state.apply(BrowseCommand::TypeChar('o'), 10);
    assert!(render_browse(&state, 10, 120).contains("jump: no"));
    state.notice = Some("config: oops".into());
    let out = render_browse(&state, 10, 120);
    assert!(out.contains("config: oops") && !out.contains("jump: "));

    let vim = BrowseState::open(&root).with_mode(BrowseKeys::Vim);
    assert!(render_browse(&vim, 10, 120).contains("j/k"));
}

#[test]
fn render_no_match_footer_is_red_and_marks_failing_suffix() {
    let mut state = BrowseState::open(&jump_fixture("jump-nomatch"));
    for c in ['n', 'o', 'x', 'y'] {
        state.apply(BrowseCommand::TypeChar(c), 10);
    }
    let out = render_browse(&state, 10, 120);
    let footer = out.lines().last().unwrap();
    assert!(footer.starts_with("\x1b[31m"), "red footer: {footer:?}");
    assert!(footer.contains("jump: no"));
    assert!(
        footer.contains("\x1b[7mxy"),
        "failing suffix reversed: {footer:?}"
    );
    assert!(footer.contains("no match"));
    assert!(footer.contains("Backspace"));
}

#[test]
fn render_no_match_footer_respects_width() {
    let mut state = BrowseState::open(&jump_fixture("jump-narrow"));
    for c in ['n', 'o', 'x'] {
        state.apply(BrowseCommand::TypeChar(c), 10);
    }
    let out = render_browse(&state, 10, 12);
    let footer = out.lines().last().unwrap();
    let visible: String = strip_ansi(footer);
    assert!(visible.chars().count() <= 12, "{visible:?}");
}

#[test]
fn notice_clears_on_next_key() {
    let mut state = BrowseState::open(&jump_fixture("notice-clear"));
    state.notice = Some("config: unknown browse_keys \"x\", using jump".into());
    state.apply(BrowseCommand::MoveDown, 10);
    assert_eq!(state.notice, None);
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

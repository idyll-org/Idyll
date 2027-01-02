use super::super::*;

fn vim(text: &str) -> CellEditor {
    CellEditor::new(0, text, Mode::Normal).with_keys(Keys::Vim)
}

fn keys(e: &mut CellEditor, s: &str) {
    for c in s.chars() {
        let key = match c {
            '⎋' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
            '⏎' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            '®' => KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL),
            c => KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
        };
        e.key(key);
    }
}

#[test]
fn dd_deletes_the_line_and_p_puts_it_back_below() {
    let mut e = vim("one\n  two\nthree");
    e.put_line_col(1, 4);
    keys(&mut e, "d");
    assert!(e.waiting(), "d waits for its motion");
    assert_eq!(e.body(), "one\n  two\nthree\n");
    keys(&mut e, "d");
    assert!(!e.waiting());
    assert_eq!(e.body(), "one\nthree\n");
    assert_eq!(e.register, "  two\n");
    assert_eq!(e.position(), (1, 0));
    keys(&mut e, "p");
    assert_eq!(e.body(), "one\nthree\n  two\n");
    keys(&mut e, "uu");
    assert_eq!(e.body(), "one\n  two\nthree\n");
}

#[test]
fn dd_on_the_last_line_takes_the_break_before_it_and_a_count_takes_more() {
    let mut e = vim("one\ntwo");
    e.put_line_col(1, 0);
    keys(&mut e, "dd");
    assert_eq!(e.body(), "one\n");
    assert_eq!(e.register, "two\n");
    let mut e = vim("a\nb\nc\nd");
    keys(&mut e, "2dd");
    assert_eq!(e.body(), "c\nd\n");
    keys(&mut e, "d2d");
    assert_eq!(e.body(), "");
}

#[test]
fn x_deletes_characters_and_words_move_without_selecting() {
    let mut e = vim("steps n = 1");
    keys(&mut e, "x");
    assert_eq!(e.body(), "teps n = 1\n");
    keys(&mut e, "w");
    assert_eq!(e.position(), (0, 5));
    assert_eq!(e.selection(), None, "vim's w selects nothing");
    keys(&mut e, "2x");
    assert_eq!(e.body(), "teps = 1\n");
    keys(&mut e, "$");
    assert_eq!(e.position(), (0, 7), "on the last character");
    keys(&mut e, "0");
    assert_eq!(e.position(), (0, 0));
    keys(&mut e, "X");
    assert_eq!(e.body(), "teps = 1\n", "nothing before the cursor");
}

#[test]
fn operators_take_motions() {
    let mut e = vim("steps n = 1 + steps n");
    keys(&mut e, "dw");
    assert_eq!(e.body(), "n = 1 + steps n\n");
    keys(&mut e, "cwm⎋");
    assert_eq!(e.body(), "m = 1 + steps n\n");
    keys(&mut e, "wd$");
    assert_eq!(e.body(), "m \n");
    let mut e = vim("go x\nlast");
    keys(&mut e, "wdw");
    assert_eq!(e.body(), "go \nlast\n", "dw stops at the line's end");
    let mut e = vim("a\nb\nc");
    keys(&mut e, "dj");
    assert_eq!(e.body(), "c\n", "j is of lines");
    let mut e = vim("a\nb\nc");
    keys(&mut e, "jdG");
    assert_eq!(e.body(), "a\n");
    keys(&mut e, "yyP");
    assert_eq!(e.body(), "a\na\n");
}

#[test]
fn counts_move_and_gg_g_go_to_lines() {
    let mut e = vim("a\nb\nc\nd\ne");
    keys(&mut e, "3j");
    assert_eq!(e.line(), 3);
    keys(&mut e, "gg");
    assert_eq!(e.line(), 0);
    keys(&mut e, "G");
    assert_eq!(e.line(), 4);
    keys(&mut e, "2G");
    assert_eq!(e.line(), 1);
}

#[test]
fn big_d_c_y_and_cc_keep_the_indent() {
    let mut e = vim("  let x = 1\n  in x");
    keys(&mut e, "wwD");
    assert_eq!(e.body(), "  let \n  in x\n");
    keys(&mut e, "jccy⎋");
    assert_eq!(e.body(), "  let \n  y\n");
    keys(&mut e, "0C z⎋");
    assert_eq!(e.body(), "  let \n z\n");
    keys(&mut e, "kYp");
    assert_eq!(e.body(), "  let \n  let \n z\n");
}

#[test]
fn text_objects_inside_words_brackets_and_quotes() {
    let mut e = vim("f (g x) \"hi there\"");
    keys(&mut e, "wwdiw");
    assert_eq!(e.body(), "f ( x) \"hi there\"\n");
    keys(&mut e, "ci(y⎋");
    assert_eq!(e.body(), "f (y) \"hi there\"\n");
    keys(&mut e, "$di\"");
    assert_eq!(e.body(), "f (y) \"\"\n");
    keys(&mut e, "0daw");
    assert_eq!(e.body(), "(y) \"\"\n");
    keys(&mut e, "da(");
    assert_eq!(e.body(), " \"\"\n");
}

#[test]
fn visual_modes_select_and_act() {
    let mut e = vim("one\ntwo\nthree");
    keys(&mut e, "Vj");
    assert_eq!(e.mode, Mode::Select);
    assert!(e.line_visual());
    assert_eq!(e.selection(), Some((0, 8)), "whole lines");
    keys(&mut e, "d");
    assert_eq!((e.mode, e.body().as_str()), (Mode::Normal, "three\n"));
    keys(&mut e, "vlly");
    assert_eq!(e.register, "thr");
    assert_eq!(e.selection(), None);
    keys(&mut e, "vl⎋");
    assert_eq!((e.mode, e.selection()), (Mode::Normal, None));
    assert_eq!(e.position(), (0, 1), "where the move left it");
    keys(&mut e, "vlc");
    assert_eq!(e.mode, Mode::Insert);
    assert_eq!(e.body(), "tee\n");
}

#[test]
fn esc_leaves_insert_mode_one_character_back_and_leaves_the_cell_after() {
    let mut e = vim("");
    keys(&mut e, "iab⎋");
    assert_eq!(e.position(), (0, 1), "on the last character typed");
    assert_eq!(e.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), Edit::Leave);
    keys(&mut e, "d");
    assert_eq!(e.key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)), Edit::Moved, "Esc drops the d first");
    assert!(!e.waiting());
}

#[test]
fn indent_join_replace_and_redo() {
    let mut e = vim("a\nb\nc");
    keys(&mut e, ">>");
    assert_eq!(e.body(), "  a\nb\nc\n");
    keys(&mut e, "<<");
    assert_eq!(e.body(), "a\nb\nc\n");
    keys(&mut e, "J");
    assert_eq!(e.body(), "a b\nc\n");
    assert_eq!(e.position(), (0, 1), "on the space put between them");
    keys(&mut e, "$rz");
    assert_eq!(e.body(), "a z\nc\n");
    keys(&mut e, "u");
    assert_eq!(e.body(), "a b\nc\n");
    keys(&mut e, "®");
    assert_eq!(e.body(), "a z\nc\n");
}

#[test]
fn dot_repeats_the_last_change() {
    let mut e = vim("a\nb\nc\nd");
    keys(&mut e, "dd..");
    assert_eq!(e.body(), "d\n");
    let mut e = vim("x y z");
    keys(&mut e, "cwq⎋w.w.");
    assert_eq!(e.body(), "q q q\n");
    let mut e = vim("a\nb");
    keys(&mut e, "Ai!⎋j.");
    assert_eq!(e.body(), "ai!\nbi!\n");
}

#[test]
fn percent_goes_to_the_matching_bracket() {
    let mut e = vim("f (g [x]) y");
    keys(&mut e, "%");
    assert_eq!(e.position(), (0, 8));
    keys(&mut e, "%");
    assert_eq!(e.position(), (0, 2));
}

#[test]
fn g_keys_the_view_acts_on_stay() {
    let mut e = vim("steps");
    keys(&mut e, "g");
    assert_eq!(e.key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE)), Edit::Definition);
    assert_eq!(e.key(KeyEvent::new(KeyCode::Char('K'), KeyModifiers::NONE)), Edit::Hover);
}

use super::*;
use crate::ui::ModelInfo;

fn models(active: Option<&str>, selected: Option<usize>) -> ModelSnapshot {
    ModelSnapshot {
        items: vec![ModelInfo {
            id: "sample-c".into(),
            name: "sample c".into(),
            ..Default::default()
        }],
        selected,
        active: active.map(str::to_owned),
        ..Default::default()
    }
}

#[test]
fn middle_truncate_keeps_both_ends() {
    assert_eq!(middle_truncate("C:/short/models", 46), "C:/short/models");
    assert_eq!(middle_truncate("abcdefghij", 5), "ab…ij");
}

#[test]
fn file_is_hidden_when_it_only_repeats_the_name() {
    assert!(!file_differs("Smile", "smile.exp.json"));
    assert!(file_differs("Smile", "joy.exp.json"));
}

#[test]
fn render_button_labels_follow_the_selected_model() {
    assert_eq!(render_label(&models(None, None), None), "Render model");
    assert_eq!(
        render_label(&models(None, Some(0)), Some(0)),
        "Render model"
    );
    assert_eq!(
        render_label(&models(Some("sample-c"), Some(0)), Some(0)),
        "Unrender model"
    );
}

#[test]
fn only_active_expression_rows_get_an_accent_outline() {
    assert_eq!(expression_stroke(true).color, theme::ACCENT);
    assert_eq!(expression_stroke(true).width, 2.0);
    assert_eq!(expression_stroke(false).color, theme::card_stroke().color);
    assert_eq!(expression_stroke(false).width, theme::card_stroke().width);
}

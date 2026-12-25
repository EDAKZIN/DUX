use super::*;

#[test]
fn cancel_token_se_comparte_entre_clones() {
    let token = CancelToken::new();
    let clone = token.clone();
    assert!(!clone.is_cancelled());
    token.cancel();
    assert!(clone.is_cancelled());
}

#[test]
fn los_estados_terminales_se_reconocen() {
    assert!(!TaskState::Running.is_terminal());
    assert!(TaskState::Cancelled.is_terminal());
    assert!(TaskState::Failed.is_terminal());
    assert!(TaskState::Finished.is_terminal());
}

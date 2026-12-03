use super::*;

#[test]
fn debug_false_emits_nothing_and_buffers_until_cleared() {
    let _guard = TEST_LOCK.lock().unwrap();
    ENABLED.store(false, Ordering::Release);
    READY.store(false, Ordering::Release);
    BUFFER.lock().unwrap().clear();
    diag!("silent {}", 7);
    assert_eq!(BUFFER.lock().unwrap().as_slice(), &["silent 7".to_owned()]);
    BUFFER.lock().unwrap().clear();
}

#[test]
fn enabling_flushes_buffer_and_later_messages() {
    let _guard = TEST_LOCK.lock().unwrap();
    ENABLED.store(false, Ordering::Release);
    READY.store(false, Ordering::Release);
    BUFFER.lock().unwrap().clear();
    diag!("buffered");
    enable(true);
    assert!(BUFFER.lock().unwrap().is_empty());
    ENABLED.store(false, Ordering::Release);
    READY.store(false, Ordering::Release);
}

#[test]
fn debug_false_after_startup_drops_instead_of_buffering() {
    let _guard = TEST_LOCK.lock().unwrap();
    enable(false);
    diag!("dropped");
    assert!(BUFFER.lock().unwrap().is_empty());
    READY.store(false, Ordering::Release);
}

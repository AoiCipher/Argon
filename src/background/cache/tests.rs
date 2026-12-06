use super::{align16, cache_path, hash64, target_size};

#[test]
fn align16_rounds_up() {
    assert_eq!(align16(16), 16);
    assert_eq!(align16(17), 32);
    assert_eq!(align16(720), 720);
    assert_eq!(align16(1), 16);
}

#[test]
fn target_size_scales_the_long_edge_to_1280() {
    assert_eq!(target_size(2560, 1440), (1280, 720));
    assert_eq!(target_size(1440, 2560), (720, 1280));
    assert_eq!(target_size(1920, 1080), (1280, 720));
}

#[test]
fn target_size_keeps_small_sources_at_16_alignment() {
    assert_eq!(target_size(640, 368), (640, 368));
    assert_eq!(target_size(100, 80), (112, 80));
}

#[test]
fn cache_key_changes_with_source_identity() {
    let a = hash64(&[b"a", b"1"]);
    let b = hash64(&[b"a", b"2"]);
    assert_ne!(a, b);
}

#[test]
fn cache_path_points_at_a_temp_file_with_the_source_hash() {
    let file = tempfile::Builder::new().tempfile().unwrap();
    let source = file.path();
    let path = cache_path(source).expect("an existing file has a cache path");
    assert!(path.starts_with(std::env::temp_dir()));
    assert_eq!(path.extension().and_then(|e| e.to_str()), Some("mp4"));
    assert_ne!(path, source);

    // A second source file hashes to a different cache file.
    let other_file = tempfile::Builder::new().tempfile().unwrap();
    let other = cache_path(other_file.path()).expect("an existing file has a cache path");
    assert_ne!(path, other);
}

use super::env_key_eq;

#[test]
fn env_keys_match_using_os_rules() {
    #[cfg(windows)]
    assert!(env_key_eq("ARGON_PROFILE", "argon_profile"));
    #[cfg(not(windows))]
    assert!(!env_key_eq("ARGON_PROFILE", "argon_profile"));
}

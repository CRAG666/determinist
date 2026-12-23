use det::exec::bound;

#[test]
fn no_limit_leaves_the_command_unchanged_with_systemd() {
    assert_eq!(bound("cargo test", None, true), "cargo test");
}

#[test]
fn no_limit_leaves_the_command_unchanged_without_systemd() {
    assert_eq!(bound("cargo test", None, false), "cargo test");
}

#[test]
fn systemd_scope_limits_memory_and_forbids_swap() {
    assert_eq!(
        bound("cargo test", Some(3), true),
        "systemd-run --user --scope --quiet -p MemoryMax=3G -p MemorySwapMax=0 sh -c 'cargo test'"
    );
}

#[test]
fn systemd_scope_quotes_a_command_with_quotes_and_spaces_as_one_word() {
    assert_eq!(
        bound("echo \"a b\"", Some(2), true),
        "systemd-run --user --scope --quiet -p MemoryMax=2G -p MemorySwapMax=0 sh -c 'echo \"a b\"'"
    );
}

#[test]
fn systemd_scope_escapes_single_quotes_in_the_command() {
    assert_eq!(
        bound("echo 'x'", Some(1), true),
        "systemd-run --user --scope --quiet -p MemoryMax=1G -p MemorySwapMax=0 sh -c 'echo '\"'\"'x'\"'\"''"
    );
}

#[test]
fn systemd_scope_with_sixty_four_gigabytes() {
    assert_eq!(
        bound("true", Some(64), true),
        "systemd-run --user --scope --quiet -p MemoryMax=64G -p MemorySwapMax=0 sh -c true"
    );
}

#[test]
fn plain_shell_limits_the_address_space_in_kibibytes() {
    assert_eq!(
        bound("cargo test", Some(3), false),
        "ulimit -v 3145728; cargo test"
    );
}

#[test]
fn plain_shell_keeps_the_command_as_it_is() {
    assert_eq!(
        bound("echo \"a b\"; echo 'c'", Some(1), false),
        "ulimit -v 1048576; echo \"a b\"; echo 'c'"
    );
}

#[test]
fn plain_shell_with_sixty_four_gigabytes() {
    assert_eq!(bound("true", Some(64), false), "ulimit -v 67108864; true");
}

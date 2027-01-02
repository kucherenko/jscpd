use cpd_tokenizer::formats::get_format_by_shebang;

#[test]
fn env_sh_names_the_same_format_as_bin_sh() {
    for line in [
        "#!/usr/bin/env sh",
        "#!/usr/bin/env sh -eu",
        "#! /usr/bin/env\tsh\r",
        "#!/usr/local/bin/env -S sh -eu",
    ] {
        let format = get_format_by_shebang(line);
        println!("{line:?} => {format:?}");
        assert_eq!(format, get_format_by_shebang("#!/bin/sh"));
    }
}

#[test]
fn sh_in_an_argument_is_not_a_shell_interpreter() {
    assert_eq!(get_format_by_shebang("#!/usr/bin/env fortune sh"), None);
    assert_eq!(
        get_format_by_shebang("#!/usr/bin/env perl sh"),
        Some("perl")
    );
}

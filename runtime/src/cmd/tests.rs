use super::*;

#[test]
fn options_c_et_k() {
    let o = parse_options("/c exit 3");
    assert_eq!(o.mode, Mode::RunAndExit);
    assert_eq!(o.command, "exit 3");
    let o = parse_options("/Q /D /K echo hi");
    assert_eq!(o.mode, Mode::RunAndStay);
    assert!(o.quiet);
    assert_eq!(o.command, "echo hi");
    let o = parse_options("/v:on /e:on /c\"echo a\"");
    assert_eq!(o.mode, Mode::RunAndExit);
    assert_eq!(o.command, "echo a");
    assert_eq!(parse_options("").mode, Mode::Interactive);
}

/// Règle de `cmd /?` : premier et dernier guillemets retirés, sauf dans le
/// cas d'un seul nom d'exécutable entre guillemets (avec un espace).
#[test]
fn guillemets_exterieurs() {
    assert_eq!(
        outer_quotes("\"echo a\" & \"echo b\"", false),
        "echo a\" & \"echo b"
    );
    assert_eq!(
        outer_quotes("\"\"C:\\a b\\x.exe\" arg\"", false),
        "\"C:\\a b\\x.exe\" arg"
    );
    assert_eq!(outer_quotes("\"exit 4\"", true), "exit 4");
    assert_eq!(outer_quotes("\"exit 5\"", false), "exit 5");
    assert_eq!(outer_quotes("exit 6\r\n", false), "exit 6");
}

#[test]
fn variables() {
    let look = |n: &str| match n.to_ascii_uppercase().as_str() {
        "A" => Some("1".to_string()),
        "PATH" => Some("C:\\x".to_string()),
        _ => None,
    };
    assert_eq!(expand_vars("echo %a%-%Path%", &look), "echo 1-C:\\x");
    assert_eq!(
        expand_vars("echo %inconnue% 50%", &look),
        "echo %inconnue% 50%"
    );
    assert_eq!(expand_vars("%%", &look), "%%");
}

#[test]
fn commandes_internes() {
    assert_eq!(
        classify("echo hello world"),
        Action::Echo("hello world".into())
    );
    assert_eq!(classify("@echo."), Action::Echo(String::new()));
    assert_eq!(classify("ECHO"), Action::EchoState);
    assert_eq!(classify("echo off"), Action::SetEcho(false));
    assert_eq!(classify("rem rien"), Action::Nothing);
    assert_eq!(classify("   "), Action::Nothing);
    assert_eq!(
        classify("exit 3"),
        Action::Exit {
            code: Some(3),
            batch_only: false
        }
    );
    assert_eq!(
        classify("exit /b 0x10"),
        Action::Exit {
            code: Some(16),
            batch_only: true
        }
    );
    assert_eq!(
        classify("EXIT"),
        Action::Exit {
            code: None,
            batch_only: false
        }
    );
    assert_eq!(
        classify("exit -1"),
        Action::Exit {
            code: Some(-1),
            batch_only: false
        }
    );
    assert_eq!(
        classify("exitcode.exe 3010"),
        Action::Run {
            program: "exitcode.exe".into(),
            args: " 3010".into()
        }
    );
    assert_eq!(
        classify("\"C:\\a b\\x.exe\" -v"),
        Action::Run {
            program: "\"C:\\a b\\x.exe\"".into(),
            args: " -v".into()
        }
    );
}

#[test]
fn outils_integres() {
    assert_eq!(resolve("cmd"), Some(Launch::Builtin("cmd.exe")));
    assert_eq!(resolve("REG.EXE"), Some(Launch::Builtin("reg.exe")));
    assert_eq!(
        resolve("C:\\Windows\\System32\\msiexec.exe"),
        Some(Launch::Builtin("msiexec.exe"))
    );
    assert_eq!(resolve("winlux-programme-qui-n-existe-pas"), None);
}

#[test]
fn nom_de_cmd() {
    assert!(is_cmd(Path::new("cmd.exe")));
    assert!(is_cmd(Path::new("C:\\Windows\\System32\\CMD.EXE")));
    assert!(!is_cmd(Path::new("cmdx.exe")));
}

#[test]
fn shell_echo_et_exit() {
    let mut sh = Shell::new(true);
    let mut out = Vec::new();
    assert!(sh.run_line("echo bonjour", &mut out).is_ok());
    assert!(sh.run_line("echo off", &mut out).is_ok());
    assert!(sh.run_line("echo", &mut out).is_ok());
    assert_eq!(String::from_utf8(out).unwrap(), "bonjour\nECHO is off.\n");
    sh.errorlevel = 7;
    match sh.run_line("exit", &mut Vec::new()) {
        Err(ExitRequest(code)) => assert_eq!(code, 7),
        Ok(()) => panic!("exit doit quitter"),
    }
    assert!(sh
        .run_line("winlux-programme-qui-n-existe-pas", &mut Vec::new())
        .is_ok());
    assert_eq!(sh.errorlevel, NOT_FOUND);
}

#[test]
fn ligne_rebatie_depuis_linux() {
    let a = |v: &[&str]| linux_args_tail(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    assert_eq!(a(&["/c", "exit 3"]), "/c \"exit 3\"");
    assert_eq!(
        a(&["/c", "echo a ^& b \"c | d\""]),
        "/c echo a ^& b \"c | d\""
    );
    assert_eq!(a(&["/c", "echo", "x"]), "/c echo x");
}

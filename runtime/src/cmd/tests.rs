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

mod partie2_672 {
    use super::super::parse::{parse, Node, Redir, RedirKind};
    use super::super::*;

    fn simple(text: &str) -> Node {
        Node::Simple {
            text: text.into(),
            redirs: Vec::new(),
        }
    }

    #[test]
    fn priorites_des_operateurs() {
        // `&` le plus faible, puis `&&`/`||`, puis `|`.
        let n = parse("a & b && c | d").unwrap();
        assert_eq!(
            n,
            Node::Seq(
                Box::new(simple("a ")),
                Box::new(Node::And(
                    Box::new(simple("b ")),
                    Box::new(Node::Pipe(Box::new(simple("c ")), Box::new(simple("d"))))
                ))
            )
        );
        let n = parse("a || b && c").unwrap();
        assert_eq!(
            n,
            Node::And(
                Box::new(Node::Or(Box::new(simple("a ")), Box::new(simple("b ")))),
                Box::new(simple("c"))
            )
        );
    }

    #[test]
    fn guillemets_echappement_et_blocs() {
        assert_eq!(parse("echo \"a & b\"").unwrap(), simple("echo \"a & b\""));
        assert_eq!(parse("echo a ^& b ^> c").unwrap(), simple("echo a & b > c"));
        assert_eq!(
            parse("(echo a & echo b) > out.txt").unwrap(),
            Node::Group {
                body: Box::new(Node::Seq(
                    Box::new(simple("echo a ")),
                    Box::new(simple("echo b"))
                )),
                redirs: vec![Redir {
                    fd: 1,
                    kind: RedirKind::Write("out.txt".into())
                }]
            }
        );
        // `)` hors bloc : texte ordinaire.
        assert_eq!(parse("echo (x)").unwrap(), simple("echo (x)"));
        assert!(parse("(echo a").is_err());
    }

    #[test]
    fn redirections() {
        let n = parse("prog arg 2>nul >>\"C:\\a b.log\" <in.txt 2>&1").unwrap();
        assert_eq!(
            n,
            Node::Simple {
                text: "prog arg    ".into(),
                redirs: vec![
                    Redir {
                        fd: 2,
                        kind: RedirKind::Write("nul".into())
                    },
                    Redir {
                        fd: 1,
                        kind: RedirKind::Append("C:\\a b.log".into())
                    },
                    Redir {
                        fd: 0,
                        kind: RedirKind::Read("in.txt".into())
                    },
                    Redir {
                        fd: 2,
                        kind: RedirKind::Dup(1)
                    },
                ]
            }
        );
        // Un chiffre collé au mot précédent n'est pas un descripteur.
        assert_eq!(
            parse("echo a2>x").unwrap(),
            Node::Simple {
                text: "echo a2".into(),
                redirs: vec![Redir {
                    fd: 1,
                    kind: RedirKind::Write("x".into())
                }]
            }
        );
        assert!(parse("echo >").is_err());
    }

    fn scratch(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("winlux-cmd2-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn enchainements_et_codes() {
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        assert!(sh.run_line("echo a& echo b", &mut out).is_ok());
        assert!(sh
            .run_line("pas-un-programme-672 || echo repli", &mut out)
            .is_ok());
        assert_eq!(sh.errorlevel, 0);
        assert!(sh
            .run_line("pas-un-programme-672 && echo jamais", &mut out)
            .is_ok());
        assert_eq!(sh.errorlevel, NOT_FOUND);
        assert!(sh.run_line("echo ok && echo aussi", &mut out).is_ok());
        assert_eq!(String::from_utf8(out).unwrap(), "a\nb\nrepli\nok \naussi\n");
        match sh.run_line("echo avant & exit 4 & echo apres", &mut Vec::new()) {
            Err(ExitRequest(4)) => {}
            _ => panic!("exit 4 attendu"),
        }
    }

    #[test]
    fn redirections_et_tubes_de_bout_en_bout() {
        let d = scratch("e2e");
        let f = d.join("sortie.txt");
        let path = f.to_string_lossy().into_owned();
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        assert!(sh.run_line(&format!("echo un>{path}"), &mut out).is_ok());
        assert!(sh
            .run_line(&format!("(echo deux & echo trois) >> {path}"), &mut out)
            .is_ok());
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "un\ndeux \ntrois\n");
        // Tube vers un programme Linux, sortie dans un fichier.
        let g = d.join("tube.txt");
        let gp = g.to_string_lossy().into_owned();
        assert!(sh
            .run_line(&format!("echo abc| tr a-z A-Z > {gp}"), &mut out)
            .is_ok());
        assert_eq!(sh.errorlevel, 0);
        assert_eq!(std::fs::read_to_string(&g).unwrap(), "ABC\n");
        // Entrée redirigée.
        assert!(sh
            .run_line(&format!("tr a-z A-Z < {path} > {gp}"), &mut out)
            .is_ok());
        assert_eq!(std::fs::read_to_string(&g).unwrap(), "UN\nDEUX \nTROIS\n");
        // nul et 2>&1 : rien à l'écran, rien d'écrit.
        assert!(sh
            .run_line("pas-un-programme-672 >nul 2>&1", &mut out)
            .is_ok());
        assert_eq!(sh.errorlevel, NOT_FOUND);
        assert!(out.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }
}

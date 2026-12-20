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

mod partie3_675 {
    use super::super::vars::*;
    use super::super::*;
    use std::collections::HashMap;

    struct Map(HashMap<String, String>);
    impl ArithVars for Map {
        fn get(&self, name: &str) -> Option<String> {
            self.0.get(&name.to_ascii_lowercase()).cloned()
        }
        fn set(&mut self, name: &str, value: i32) {
            self.0.insert(name.to_ascii_lowercase(), value.to_string());
        }
    }

    fn calc(expr: &str, m: &mut Map) -> Result<i32, i32> {
        evaluate(expr, m).map_err(|e| e.code)
    }

    #[test]
    fn arithmetique() {
        let mut m = Map(HashMap::new());
        assert_eq!(calc("7*(2+4)", &mut m), Ok(42));
        assert_eq!(calc("1+2*3-4/2", &mut m), Ok(5));
        assert_eq!(calc("0x10 << 2", &mut m), Ok(64));
        assert_eq!(calc("010 + 1", &mut m), Ok(9));
        assert_eq!(calc("-7 / 2", &mut m), Ok(-3));
        assert_eq!(calc("-7 % 3", &mut m), Ok(-1));
        assert_eq!(calc("!0 + ~0", &mut m), Ok(0));
        assert_eq!(calc("6 & 3 | 8 ^ 1", &mut m), Ok(11));
        assert_eq!(calc("x=5, y=x*2, x+=y", &mut m), Ok(15));
        assert_eq!(m.get("x").as_deref(), Some("15"));
        assert_eq!(calc("y <<= 1", &mut m), Ok(20));
        assert_eq!(calc("inconnue + 1", &mut m), Ok(1));
        assert_eq!(calc("\"3+4\"", &mut m), Ok(7));
        assert_eq!(calc("2147483647 + 1", &mut m), Ok(i32::MIN));
        assert_eq!(calc("1/0", &mut m), Err(ERR_DIV_ZERO));
        assert_eq!(calc("(1+2", &mut m), Err(ERR_UNBALANCED));
        assert_eq!(calc("1 +", &mut m), Err(ERR_MISSING_OPERAND));
        assert_eq!(calc("09", &mut m), Err(ERR_INVALID_NUMBER));
    }

    #[test]
    fn modificateurs() {
        assert_eq!(apply_modifier("abcdef", "~1,3").as_deref(), Some("bcd"));
        assert_eq!(apply_modifier("abcdef", "~-2").as_deref(), Some("ef"));
        assert_eq!(apply_modifier("abcdef", "~0,-2").as_deref(), Some("abcd"));
        assert_eq!(apply_modifier("abcdef", "~10").as_deref(), Some(""));
        assert_eq!(
            apply_modifier("Hello World", "o=0").as_deref(),
            Some("Hell0 W0rld")
        );
        assert_eq!(
            apply_modifier("Hello World", "WORLD=you").as_deref(),
            Some("Hello you")
        );
        assert_eq!(apply_modifier("a.b.c", "*.=").as_deref(), Some("b.c"));
        assert_eq!(apply_modifier("abc", "=x"), None);
        let look = |n: &str| (n.eq_ignore_ascii_case("v")).then(|| "abcdef".to_string());
        assert_eq!(
            expand_percent("[%v:~2,2%] [%v:cd=X%] [%w:~1%]", &look),
            "[cd] [abXef] [%w:~1%]"
        );
        assert_eq!(expand_delayed("!v:~-1! !w! ^!", &look), "f  !");
    }

    #[test]
    fn variables_dynamiques() {
        assert_eq!(dynamic("cmdextversion", 0).as_deref(), Some("2"));
        assert_eq!(dynamic("ERRORLEVEL", 7).as_deref(), Some("7"));
        let r: u32 = dynamic("RANDOM", 0).unwrap().parse().unwrap();
        assert!(r <= 32767);
        assert!(dynamic("DATE", 0).unwrap().contains('/'));
        assert!(dynamic("TIME", 0).unwrap().contains(':'));
    }

    #[test]
    fn set_setlocal_et_retarde() {
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        let name = format!("WLXT675_{}", std::process::id());
        sh.run_line(&format!("set {name}=un deux"), &mut out).ok();
        assert_eq!(std::env::var(&name).as_deref(), Ok("un deux"));
        sh.run_line(
            &format!("set \"{}=trois\" ignoré", name.to_lowercase()),
            &mut out,
        )
        .ok();
        assert_eq!(std::env::var(&name).as_deref(), Ok("trois"));
        sh.run_line(&format!("set {name}"), &mut out).ok();
        sh.run_line(&format!("set /a {name}+=1 >nul & echo %{name}%"), &mut out)
            .ok();
        // `%…%` est développé à la lecture de la ligne : encore « trois ».
        sh.run_line(&format!("echo %{name}%"), &mut out).ok();
        sh.delayed = true;
        sh.run_line(&format!("set {name}=a& echo !{name}!"), &mut out)
            .ok();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("{name}=trois\ntrois\n1\na\n")
        );
        // setlocal / endlocal dans un fichier de commandes.
        sh.in_batch = true;
        sh.run_line("setlocal disabledelayedexpansion", &mut Vec::new())
            .ok();
        assert!(!sh.delayed);
        sh.run_line(&format!("set {name}=local"), &mut Vec::new())
            .ok();
        sh.run_line("endlocal", &mut Vec::new()).ok();
        assert!(sh.delayed);
        assert_eq!(std::env::var(&name).as_deref(), Ok("a"));
        sh.run_line(&format!("set {name}="), &mut Vec::new()).ok();
        assert!(std::env::var(&name).is_err());
        assert!(sh.run_line(&format!("set {name}"), &mut Vec::new()).is_ok());
        assert_eq!(sh.errorlevel, 1);
        assert!(parse_options("/v:on /c echo").delayed);
    }

    #[test]
    fn set_p_lit_une_ligne() {
        let d = std::env::temp_dir().join(format!("winlux-675-{}", std::process::id()));
        std::fs::write(&d, "réponse\nsuite\n").unwrap();
        let name = format!("WLXP675_{}", std::process::id());
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        sh.run_line(
            &format!("set /p {name}=Question : < {}", d.display()),
            &mut out,
        )
        .ok();
        assert_eq!(sh.errorlevel, 0);
        assert_eq!(std::env::var(&name).as_deref(), Ok("réponse"));
        assert_eq!(String::from_utf8(out).unwrap(), "Question : ");
        std::env::remove_var(&name);
        let _ = std::fs::remove_file(&d);
    }
}

mod partie4_679 {
    use super::super::builtins::*;
    use super::super::*;

    #[test]
    fn jokers_et_renommage() {
        assert!(wildcard_match("*.TXT", "notes.txt"));
        assert!(wildcard_match("a?c*", "abcdef"));
        assert!(wildcard_match("*.*", "sans_point"));
        assert!(!wildcard_match("*.txt", "notes.txt.bak"));
        assert!(wildcard_match("*.", "sans_point"));
        assert_eq!(rename_with("*.bak", "notes.txt"), "notes.bak");
        assert_eq!(rename_with("nouveau.*", "notes.txt"), "nouveau.txt");
        assert_eq!(rename_with("x?*.txt", "abc.doc"), "xbc.txt");
        assert_eq!(rename_with("fixe.txt", "abc.doc"), "fixe.txt");
    }

    #[test]
    fn noms_des_commandes() {
        assert_eq!(split("cd.."), Some(("cd".into(), "..")));
        assert_eq!(split("DIR /b"), Some(("dir".into(), " /b")));
        assert_eq!(split("md\\a"), Some(("md".into(), "\\a")));
        assert_eq!(split("dirx"), None);
        assert_eq!(split("typo.exe"), None);
    }

    /// Fichiers et dossiers de bout en bout, dans un dossier temporaire
    /// (le dossier courant du processus de test n'est pas changé).
    #[test]
    fn fichiers_et_dossiers() {
        let d = std::env::temp_dir().join(format!("winlux-679-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = |s: &str| format!("{}/{s}", d.display());
        let mut sh = Shell::new(true);
        let run = |sh: &mut Shell, line: &str| -> (i32, String) {
            let mut out = Vec::new();
            let _ = sh.run_line(line, &mut out);
            (sh.errorlevel, String::from_utf8_lossy(&out).into_owned())
        };
        assert_eq!(run(&mut sh, &format!("md {}", p("a/b/c"))).0, 0);
        assert_eq!(run(&mut sh, &format!("md {}", p("a"))).0, 1);
        std::fs::write(p("un.txt"), "un\n").unwrap();
        std::fs::write(p("deux.txt"), "deux\n").unwrap();
        assert_eq!(
            run(&mut sh, &format!("copy {} {} >nul", p("*.txt"), p("a/b"))).0,
            0
        );
        assert!(std::path::Path::new(&p("a/b/un.txt")).is_file());
        assert_eq!(
            run(
                &mut sh,
                &format!(
                    "copy {}+{} {} >nul",
                    p("un.txt"),
                    p("deux.txt"),
                    p("cat.txt")
                )
            )
            .0,
            0
        );
        assert_eq!(std::fs::read_to_string(p("cat.txt")).unwrap(), "un\ndeux\n");
        assert_eq!(
            run(
                &mut sh,
                &format!("move {} {} >nul", p("a/b/un.txt"), p("a"))
            )
            .0,
            0
        );
        assert!(std::path::Path::new(&p("a/un.txt")).is_file());
        assert_eq!(run(&mut sh, &format!("ren {} *.bak", p("a/un.txt"))).0, 0);
        assert!(std::path::Path::new(&p("a/un.bak")).is_file());
        assert_eq!(
            run(&mut sh, &format!("type {}", p("a/un.bak"))),
            (0, "un\n".into())
        );
        let (code, listing) = run(&mut sh, &format!("dir /b {}", p("*.txt")));
        assert_eq!(code, 0);
        assert_eq!(listing, "cat.txt\ndeux.txt\nun.txt\n");
        let (code, listing) = run(&mut sh, &format!("dir /b /a:d {}", d.display()));
        assert_eq!((code, listing.as_str()), (0, "a\n"));
        assert_eq!(run(&mut sh, &format!("dir {}", p("*.rien"))).0, 1);
        assert_eq!(run(&mut sh, &format!("del /q {}", p("*.txt"))).0, 0);
        assert!(!std::path::Path::new(&p("un.txt")).exists());
        assert_eq!(run(&mut sh, &format!("del {}", p("absent.txt"))).0, 1);
        assert_eq!(run(&mut sh, &format!("rd {}", p("a"))).0, 1);
        assert_eq!(run(&mut sh, &format!("rd /s /q {}", p("a"))).0, 0);
        assert!(!std::path::Path::new(&p("a")).exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}

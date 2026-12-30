use super::*;

/// Les commandes de cmd lisent et changent l'environnement du processus
/// (set, setlocal/endlocal, prompt) : les tests passent un à un, sinon
/// l'endlocal de l'un efface le %PROMPT% de l'autre.
pub(crate) fn serie() -> std::sync::MutexGuard<'static, ()> {
    crate::mounts::TEST_ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

#[test]
fn options_c_et_k() {
    let _serie = crate::cmd::tests::serie();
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
    let _serie = crate::cmd::tests::serie();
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
    let _serie = crate::cmd::tests::serie();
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
    let _serie = crate::cmd::tests::serie();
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
    let _serie = crate::cmd::tests::serie();
    assert_eq!(resolve("cmd"), Some(Launch::Builtin("cmd.exe")));
    assert_eq!(resolve("REG.EXE"), Some(Launch::Builtin("reg.exe")));
    // #1519 : `powershell` tapé dans l'invite trouve le relais.
    assert_eq!(
        resolve("powershell"),
        Some(Launch::Builtin("powershell.exe"))
    );
    assert_eq!(resolve("PWSH.EXE"), Some(Launch::Builtin("powershell.exe")));
    assert_eq!(
        resolve("C:\\Windows\\System32\\msiexec.exe"),
        Some(Launch::Builtin("msiexec.exe"))
    );
    assert_eq!(resolve("winlux-programme-qui-n-existe-pas"), None);
}

#[test]
fn nom_de_cmd() {
    let _serie = crate::cmd::tests::serie();
    assert!(is_cmd(Path::new("cmd.exe")));
    assert!(is_cmd(Path::new("C:\\Windows\\System32\\CMD.EXE")));
    assert!(!is_cmd(Path::new("cmdx.exe")));
}

#[test]
fn shell_echo_et_exit() {
    let _serie = crate::cmd::tests::serie();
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
    let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
        assert_eq!(dynamic("cmdextversion", 0).as_deref(), Some("2"));
        assert_eq!(dynamic("ERRORLEVEL", 7).as_deref(), Some("7"));
        let r: u32 = dynamic("RANDOM", 0).unwrap().parse().unwrap();
        assert!(r <= 32767);
        assert!(dynamic("DATE", 0).unwrap().contains('/'));
        assert!(dynamic("TIME", 0).unwrap().contains(':'));
    }

    #[test]
    fn set_setlocal_et_retarde() {
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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
        let _serie = crate::cmd::tests::serie();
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

/// Partie 5 (#684) : fichiers de commandes.
mod partie5_684 {
    use super::super::batch::*;
    use super::super::parse::{parse, Cond, Node};
    use super::super::*;

    fn dossier(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("winlux-684-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Exécute un fichier de commandes ; rend le code et ce qu'il écrit
    /// avec `echo`.
    fn lancer(tag: &str, script: &str, args: &str) -> (i32, String) {
        let d = dossier(tag);
        let f = d.join("t.bat");
        std::fs::write(&f, script.replace('\n', "\r\n")).unwrap();
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        let code = match sh.run_batch(&f, &f.to_string_lossy(), args, &Io::inherit(), &mut out) {
            Ok(c) => c,
            Err(ExitRequest(c)) => -c,
        };
        let _ = std::fs::remove_dir_all(&d);
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn analyse_if_for_et_blocs() {
        let _serie = crate::cmd::tests::serie();
        match parse("if /i \"%x%\"==\"A\" (echo oui) else echo non").unwrap() {
            Node::If {
                cond: Cond::Compare {
                    op, ignore_case, ..
                },
                not,
                otherwise,
                ..
            } => {
                assert_eq!(op, "==");
                assert!(ignore_case && !not && otherwise.is_some());
            }
            n => panic!("{n:?}"),
        }
        match parse("if not errorlevel 2 echo petit").unwrap() {
            Node::If {
                cond: Cond::ErrorLevel(2),
                not: true,
                ..
            } => {}
            n => panic!("{n:?}"),
        }
        match parse("for /f \"tokens=1,2 delims=,\" %a in ('dir /b') do echo %a %b").unwrap() {
            Node::For(f) => {
                assert_eq!((f.kind.as_str(), f.var), ("f", 'a'));
                assert_eq!(f.options.as_deref(), Some("tokens=1,2 delims=,"));
                assert_eq!(f.set, "'dir /b'");
                assert_eq!(f.body, "echo %a %b");
            }
            n => panic!("{n:?}"),
        }
        assert!(parse("(\n echo a\n echo b\n)").is_ok());
        assert!(parse("rem a & b | c > d").is_ok());
        assert!(parse("if 1==").is_err());
        assert!(parse("for %a in (1) do").is_err());
    }

    #[test]
    fn lignes_logiques_et_etiquettes() {
        let _serie = crate::cmd::tests::serie();
        let l: Vec<String> = [
            "echo a^",
            "b",
            "if 1==1 (",
            "  echo x",
            ")",
            ":fin x",
            "::rem",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(logical_line(&l, 0), ("echo ab".to_string(), 2));
        assert_eq!(
            logical_line(&l, 2),
            ("if 1==1 (\n  echo x\n)".to_string(), 5)
        );
        assert_eq!(label_of(":Fin x"), Some("fin".into()));
        assert_eq!(label_of("::rem"), None);
        assert_eq!(find_label(&l, ":FIN", 6), Some(6));
        assert_eq!(split_params("a, \"b c\";d=e"), ["a", "\"b c\"", "d", "e"]);
    }

    #[test]
    fn modificateurs_de_parametres() {
        let _serie = crate::cmd::tests::serie();
        assert_eq!(
            modify("\"C:\\Program Files\\a.txt\"", ""),
            "C:\\Program Files\\a.txt"
        );
        assert_eq!(modify("C:\\dir\\sous\\nom.tar.gz", "d"), "C:");
        assert_eq!(modify("C:\\dir\\sous\\nom.tar.gz", "p"), "\\dir\\sous\\");
        assert_eq!(modify("C:\\dir\\sous\\nom.tar.gz", "nx"), "nom.tar.gz");
        assert_eq!(
            modify("C:\\dir\\sous\\nom.tar.gz", "dpn"),
            "C:\\dir\\sous\\nom.tar"
        );
        assert_eq!(full_windows_path("C:\\a\\..\\b\\.\\c"), "C:\\b\\c");
        let vars = [('f', "C:\\x\\y.txt".to_string()), ('i', "3".to_string())];
        assert_eq!(
            substitute("%i %~nf %~nxf %f %%", &vars),
            "3 y y.txt C:\\x\\y.txt %%"
        );
    }

    #[test]
    fn options_for_f() {
        let _serie = crate::cmd::tests::serie();
        let o = parse_f_options("tokens=2,4* delims=;, skip=1 eol=#").unwrap();
        assert_eq!(
            (o.tokens.clone(), o.rest, o.skip, o.eol),
            (vec![2, 4], true, 1, Some('#'))
        );
        let v = f_tokens(
            "a;b,c;d;e f",
            &parse_f_options("tokens=2,4* delims=;,").unwrap(),
            'a',
        )
        .unwrap();
        assert_eq!(
            v,
            [('a', "b".into()), ('b', "d".into()), ('c', "e f".into())]
        );
        let o = parse_f_options("delims=").unwrap();
        assert!(o.delims.is_empty());
        assert!(parse_f_options("pas=1").is_err());
    }

    #[test]
    fn fichier_de_commandes_complet() {
        let _serie = crate::cmd::tests::serie();
        let (code, out) = lancer(
            "complet",
            "@echo off\n\
             setlocal enabledelayedexpansion\n\
             set n=0\n\
             for /l %%i in (1,1,4) do set /a n+=%%i\n\
             if %n% EQU 10 (echo dix) else echo autre\n\
             if not \"%~1\"==\"\" echo un=%~1 deux=%2 tout=%*\n\
             call :sous a \"b c\"\n\
             echo retour=%errorlevel%\n\
             set k=0\n\
             :boucle\n\
             set /a k+=1\n\
             if !k! LSS 3 goto boucle\n\
             echo k=!k!\n\
             for %%x in (p q) do (\n\
               echo [%%x]\n\
             )\n\
             for /f \"tokens=2 delims=-\" %%a in (\"x-y-z\") do echo f=%%a\n\
             exit /b 7\n\
             echo jamais\n\
             :sous\n\
             echo dans=%0 %~2\n\
             shift\n\
             echo apres=%1\n\
             exit /b 3\n",
            "\"premier\" second",
        );
        assert_eq!(
            out,
            "dix\nun=premier deux=second tout=\"premier\" second\ndans=:sous b c\napres=b c\n\
             retour=3\nk=3\n[p]\n[q]\nf=y\n"
                .replace("apres=b c", "apres=\"b c\"")
        );
        assert_eq!(code, 7);
    }

    #[test]
    fn echo_actif_affiche_les_commandes_et_setlocal_se_ferme() {
        let _serie = crate::cmd::tests::serie();
        std::env::remove_var("WINLUX_684_VAR");
        let (code, out) = lancer(
            "echo",
            "set WINLUX_684_VAR=1\nsetlocal\nset WINLUX_684_VAR=2\n@echo fin\n",
            "",
        );
        assert_eq!(code, 0);
        assert!(out.contains(">set WINLUX_684_VAR=1\n"), "{out}");
        assert!(out.ends_with("fin\n") && !out.contains(">@echo"), "{out}");
        // setlocal sans endlocal : fermé à la fin du fichier.
        assert_eq!(std::env::var("WINLUX_684_VAR").as_deref(), Ok("1"));
        std::env::remove_var("WINLUX_684_VAR");
    }

    #[test]
    fn for_f_sur_la_sortie_d_une_commande() {
        let _serie = crate::cmd::tests::serie();
        let (code, out) = lancer(
            "forf",
            "@echo off\nfor /f \"tokens=1,*\" %%a in ('echo un deux trois') do echo a=%%a b=%%b\n",
            "",
        );
        assert_eq!((code, out.as_str()), (0, "a=un b=deux trois\n"));
    }

    #[test]
    fn etiquette_absente_et_goto_eof() {
        let _serie = crate::cmd::tests::serie();
        let (code, out) = lancer("eof", "@echo off\ngoto :eof\necho non\n", "");
        assert_eq!((code, out.as_str()), (0, ""));
        let (code, out) = lancer("absente", "@echo off\ngoto nulle_part\necho non\n", "");
        assert_eq!((code, out.as_str()), (1, ""));
    }
}

/// Partie 6 (#688) : invite interactive.
mod partie6_688 {
    use super::super::prompt::*;
    use super::super::*;

    #[test]
    fn codes_de_l_invite() {
        let _serie = crate::cmd::tests::serie();
        assert_eq!(render("$P$G", "C:\\Users\\a", 0), "C:\\Users\\a>");
        assert_eq!(
            render("$n$q$s$l$b$a$c$f$$x$_y", "D:\\x", 0),
            "D= <|&()$x\ny"
        );
        assert_eq!(render("[$+]$p$Gab$H", "C:\\", 2), "[++]C:\\>a");
        assert_eq!(render("$V", "", 0), "Winlux cmd.exe [Version 10.0.19045]");
        assert_eq!(render("fin$", "", 0), "fin");
    }

    #[test]
    fn suite_de_ligne() {
        let _serie = crate::cmd::tests::serie();
        assert_eq!(needs_more("echo a^\r\n"), Some("echo a".into()));
        assert_eq!(needs_more("echo a^^\n"), None);
        assert_eq!(needs_more("if 1==1 (\n"), Some("if 1==1 (\n".into()));
        assert_eq!(needs_more("(echo a)\n"), None);
        assert_eq!(needs_more("echo \"(\"\n"), None);
    }

    fn session(input: &str) -> (i32, String) {
        let mut sh = Shell::new(true);
        let mut out = Vec::new();
        let mut inp = std::io::Cursor::new(input.as_bytes().to_vec());
        let code = interactive(&mut sh, &mut inp, &mut out, true, false);
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn session_redirigee() {
        let _serie = crate::cmd::tests::serie();
        let (code, out) = session("prompt 688$G\r\necho un\r\n(\r\necho deux\r\n)\r\necho a^\r\nb\r\nexit 3\r\necho jamais\r\n");
        std::env::remove_var("PROMPT");
        assert_eq!(code, 3);
        let cwd = crate::paths::to_windows(&std::env::current_dir().unwrap());
        assert_eq!(
            out,
            format!(
                "{BANNER}\n{cwd}>prompt 688$G\n\n688>echo un\nun\n\n688>(\nMore? echo deux\nMore? )\ndeux\n\n688>echo a^\nMore? b\nab\n\n688>exit 3\n"
            )
        );
    }

    #[test]
    fn echo_off_masque_l_invite() {
        let _serie = crate::cmd::tests::serie();
        let (code, out) = session("@echo off\necho x\n");
        assert_eq!(code, 0);
        assert!(out.ends_with(">@echo off\nx\n"), "{out}");
    }
}

/// Partie 7 (#690) : autres commandes.
mod partie7_690 {
    use super::super::tools::*;
    use super::super::*;

    fn outil(name: &str, tail: &str, input: &str) -> (i32, String) {
        let argv = crate::dlls::kernel32::split_windows_command_line(tail);
        let mut inp = std::io::Cursor::new(input.as_bytes().to_vec());
        let mut out = Vec::new();
        let code = run(name, tail, &argv, &mut inp, &mut out);
        (code, String::from_utf8_lossy(&out).into_owned())
    }

    #[test]
    fn find_sur_l_entree() {
        let text = "Winlux un\r\nautre\r\nWINLUX deux\r\n";
        assert_eq!(outil("find", "\"Winlux\"", text), (0, "Winlux un\n".into()));
        assert_eq!(outil("find", "/i /c \"winlux\"", text), (0, "2\n".into()));
        assert_eq!(
            outil("find", "/v /n \"Winlux\"", text),
            (0, "[2]autre\n[3]WINLUX deux\n".into())
        );
        assert_eq!(outil("find", "\"absent\"", text).0, 1);
        assert_eq!(outil("find", "sans-guillemets", text).0, 2);
    }

    #[test]
    fn find_et_findstr_sur_des_fichiers() {
        let d = std::env::temp_dir().join(format!("winlux-690-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("s")).unwrap();
        std::fs::write(d.join("a.txt"), "abc\nxyz\naz\n").unwrap();
        std::fs::write(d.join("s/b.txt"), "zz\nabz\n").unwrap();
        let a = d.join("a.txt").to_string_lossy().into_owned();
        let (code, out) = outil("find", &format!("/c \"a\" {a}"), "");
        assert_eq!(code, 0);
        assert_eq!(out, format!("\n---------- {}: 2\n", a.to_uppercase()));
        assert_eq!(outil("find", "\"a\" /nulle/part.txt", "").0, 2);
        assert_eq!(
            outil("findstr", &format!("/n /r \"^a.*z$\" {a}"), ""),
            (0, "3:az\n".into())
        );
        let (code, out) = outil("findstr", &format!("/s /m abz {}/*.txt", d.display()), "");
        assert_eq!(code, 0);
        assert!(
            out.trim_end().ends_with("b.txt") && out.lines().count() == 1,
            "{out}"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn expressions_de_findstr() {
        let m = |p: &str, l: &str| Pattern::regex(p).is_match(l, false, false, false);
        assert!(m("a.c", "xabcx"));
        assert!(m("^ab*c$", "ac") && m("^ab*c$", "abbbc") && !m("^ab*c$", "abd"));
        assert!(m("[0-9][0-9]*", "v12") && !m("[0-9]", "abc"));
        assert!(m("[^a-z]", "abC") && !m("^[^a-z]*$", "abC"));
        assert!(m("\\<mot\\>", "un mot ici") && !m("\\<mot\\>", "motif"));
        assert!(m("a\\.b", "a.b") && !m("a\\.b", "axb"));
        assert!(Pattern::regex("abc").is_match("xABCx", true, false, false));
        assert_eq!(
            outil("findstr", "\"un deux\"", "trois\ndeux\n"),
            (0, "deux\n".into())
        );
        assert_eq!(
            outil("findstr", "/c:\"un deux\"", "un deux\ndeux\n"),
            (0, "un deux\n".into())
        );
        assert_eq!(
            outil("findstr", "/x /l abc", "abc\nabcd\n"),
            (0, "abc\n".into())
        );
        assert_eq!(outil("findstr", "/v /b a", "ab\nba\n"), (0, "ba\n".into()));
    }

    #[test]
    fn sort_more_et_divers() {
        assert_eq!(outil("sort", "", "b\nA\nc\n"), (0, "A\nb\nc\n".into()));
        assert_eq!(outil("sort", "/r", "b\nA\nc\n"), (0, "c\nb\nA\n".into()));
        assert_eq!(outil("sort", "/+2", "zb\nya\n"), (0, "ya\nzb\n".into()));
        assert_eq!(outil("more", "", "1\n2\n"), (0, "1\n2\n".into()));
        assert_eq!(
            outil("chcp", "65001", ""),
            (0, "Page de codes active : 65001\n".into())
        );
        assert_eq!(outil("chcp", "abc", "").0, 1);
        let (code, out) = outil("whoami", "", "");
        assert!(code == 0 && out.contains('\\'), "{out}");
        assert_eq!(outil("choice", "/c abc /n", "c"), (3, "C\n".into()));
        assert_eq!(
            outil("choice", "/m Continuer", "x\nn"),
            (2, "Continuer [Y,N]?N\n".into())
        );
        assert_eq!(outil("choice", "/c ab /t 0 /d b", "").0, 2);
        assert_eq!(outil("choice", "/t 3", "").0, 255);
        assert_eq!(outil("timeout", "/t 100000", "").0, 1);
        assert_eq!(
            tool_name(std::path::Path::new("C:\\Windows\\System32\\MORE.COM")),
            Some("more")
        );
        assert_eq!(
            tool_name(std::path::Path::new("findstr.exe")),
            Some("findstr")
        );
        assert_eq!(tool_name(std::path::Path::new("cmd.exe")), None);
    }

    #[test]
    fn where_et_resolution() {
        let (code, out) = outil("where", "sh", "");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.lines().any(|l| l.to_lowercase().ends_with("\\sh")),
            "{out}"
        );
        assert_eq!(outil("where", "/q pas-un-programme-690", "").0, 1);
        // #1592 : les outils intégrés sont trouvés dans C:\Windows\System32.
        let (code, out) = outil("where", "cmd", "");
        assert_eq!(code, 0, "{out}");
        assert!(
            out.lines()
                .any(|l| l.eq_ignore_ascii_case("C:\\Windows\\System32\\cmd.exe")),
            "{out}"
        );
        // find et sort de Linux ne passent pas avant ceux de Winlux.
        assert!(matches!(resolve("find"), Some(Launch::Builtin("find.exe"))));
        assert!(matches!(
            resolve("SORT.EXE"),
            Some(Launch::Builtin("sort.exe"))
        ));
        assert!(matches!(resolve("more"), Some(Launch::Builtin("more.com"))));
    }

    #[test]
    fn commandes_internes_de_la_partie_7() {
        let d = std::env::temp_dir().join(format!("winlux-690-int-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("cible.txt"), "c").unwrap();
        let _serie = crate::cmd::tests::serie();
        let mut sh = Shell::new(true);
        let run = |sh: &mut Shell, line: &str| -> (i32, String) {
            let mut out = Vec::new();
            let _ = sh.run_line(line, &mut out);
            (sh.errorlevel, String::from_utf8_lossy(&out).into_owned())
        };
        let (code, out) = run(
            &mut sh,
            &format!("mklink {0}/lien.txt cible.txt", d.display()),
        );
        assert_eq!(code, 0, "{out}");
        assert_eq!(std::fs::read_to_string(d.join("lien.txt")).unwrap(), "c");
        assert_eq!(
            run(
                &mut sh,
                &format!("mklink {0}/lien.txt cible.txt", d.display())
            )
            .0,
            1
        );
        assert_eq!(
            run(
                &mut sh,
                &format!("mklink /h {0}/dur.txt {0}/cible.txt", d.display())
            )
            .0,
            0
        );
        let (code, out) = run(&mut sh, "time /t");
        assert!(
            code == 0 && out.trim().len() == 5 && out.contains(':'),
            "{out}"
        );
        assert_eq!(run(&mut sh, "date /t").0, 0);
        assert_eq!(run(&mut sh, "date 01/01/2000").0, 1);
        assert_eq!(run(&mut sh, "color 0a").0, 0);
        assert_eq!(run(&mut sh, "color 00").0, 1);
        assert_eq!(run(&mut sh, "verify on").0, 0);
        assert_eq!(run(&mut sh, "start /wait /b sh -c \"exit 4\"").0, 4);
        // #1565 : /w attend comme /wait (scripts vcredist de Steam).
        assert_eq!(run(&mut sh, "start /w \"\" sh -c \"exit 5\"").0, 5);
        assert_eq!(run(&mut sh, "start /W sh -c \"exit 6\"").0, 6);
        assert_eq!(run(&mut sh, "start /w \"\" \"sh\" -c \"exit 7\"").0, 7);
        assert_eq!(
            run(
                &mut sh,
                &format!(
                    "start \"titre\" /d {} /wait sh -c \"test -f cible.txt\"",
                    d.display()
                )
            )
            .0,
            0
        );
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// #1567 : un nom dont l'extension n'est pas dans %PATHEXT% (`vc_redist.x86`,
/// scripts vcredist de Steam) est cherché avec .exe et les autres.
#[test]
fn nom_a_point_complete_par_pathext_1567() {
    let _serie = serie();
    let d = std::env::temp_dir().join(format!("winlux-1567-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut pe = b"MZ".to_vec();
    pe.resize(64, 0);
    std::fs::write(d.join("vc_redist.x86.exe"), &pe).unwrap();
    std::fs::write(d.join("outil.v2.cmd"), "@exit /b 0\r\n").unwrap();
    let exe = format!("{}/vc_redist.x86", d.display());
    assert!(
        matches!(resolve(&exe), Some(Launch::Pe(p)) if p.ends_with("vc_redist.x86.exe")),
        "{exe}"
    );
    // Avec la barre doublée de `%~dp0\` aussi.
    let doubled = format!("{}//vc_redist.x86", d.display());
    assert!(
        matches!(resolve(&doubled), Some(Launch::Pe(_))),
        "{doubled}"
    );
    let cmd = format!("{}/outil.v2", d.display());
    assert!(matches!(resolve(&cmd), Some(Launch::Batch(_))), "{cmd}");
    // Une extension de %PATHEXT% reste telle quelle.
    assert!(resolve(&format!("{}/vc_redist.exe", d.display())).is_none());
    assert!(has_pathext("a.CMD") && has_pathext("b.exe") && !has_pathext("vc_redist.x86"));
    let _ = std::fs::remove_dir_all(&d);
}

/// #1568 : `cmd /c t.cmd` et `call t.cmd` trouvent le fichier du dossier courant.
#[test]
fn fichier_de_commandes_du_dossier_courant_1568() {
    let _serie = serie();
    let d = std::env::temp_dir().join(format!("winlux-1568-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.cmd"), "@exit /b 3\r\n").unwrap();
    let saved = std::env::current_dir().unwrap();
    std::env::set_current_dir(&d).unwrap();
    let found = resolve("t.cmd");
    let missing = resolve("absent.cmd");
    std::env::set_current_dir(saved).unwrap();
    assert!(matches!(found, Some(Launch::Batch(p)) if p.ends_with("t.cmd")));
    assert!(missing.is_none());
    let _ = std::fs::remove_dir_all(&d);
}

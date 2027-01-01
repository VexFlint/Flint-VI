// VODKA Continued, 2026-12-28. Adapt Sinkleberg's launcher and tool fixes from #442 (10467411).
pub(super) fn explain_wrong_program(tool: &str, args: &[String]) -> Option<String> {
    explain(tool, args, |file| std::path::Path::new(file).is_file())
}

fn explain(tool: &str, args: &[String], is_file: impl FnOnce(&str) -> bool) -> Option<String> {
    let first = args.first()?.as_str();
    let (purpose, valid_command) = match tool {
        "flint-shadermaker" => (
            "only builds render.pack",
            matches!(first, "make" | "settings" | "work" | "pairs" | "stage" | "fetch" | "has"),
        ),
        "flint-packtool" => (
            "only manages render.pack and render.pipelines",
            matches!(first, "list" | "check" | "unpack" | "pack" | "join" | "build"),
        ),
        _ => return None,
    };
    if valid_command || matches!(first, "help" | "-h" | "--help" | "/?") {
        return None;
    }
    // A positional file or search string can itself look like a runner flag.
    let game = |arg: &str| arg.rsplit(['/', '\\']).next().is_some_and(|name|
        name.eq_ignore_ascii_case("game_scarlett_master.exe"));
    if tool == "flint-packtool" && args.len() == 1 && !game(first) && is_file(first) {
        return None;
    }
    let runner = matches!(first, "run" | "play")
        || args.iter().any(|arg| matches!(arg.as_str(), "--execute" | "-skipToIIS") || game(arg));
    runner.then(|| {
        format!(
            "{tool}.exe {purpose} and cannot launch the game. Start Flint with Flint-Launcher.exe \
             (or point your launcher at flint-vi.exe; for a standalone native test folder, run \"1 Prepare.cmd\" and then \"2 Play.cmd\")."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::explain_wrong_program;

    #[test]
    fn runner_arguments_point_to_the_launcher() {
        let tool = env!("CARGO_BIN_NAME");
        let game = r"game\Game_Scarlett_Master.EXE";
        for args in [
            &["run", game, "--execute", "start", "-skipToIIS"][..],
            &["run"], &["play"], &["other", "--execute"], &["other", "-skipToIIS"], &[game], &["other", game],
        ] {
            let message = super::explain(tool, &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(), |_| false).unwrap();
            assert!(message.starts_with(&format!("{tool}.exe ")));
            for hint in ["cannot launch the game", "Flint-Launcher.exe", "flint-vi.exe", "1 Prepare.cmd", "2 Play.cmd"] {
                assert!(message.contains(hint));
            }
        }
    }

    #[test]
    fn packtool_keeps_the_single_file_shorthand_for_existing_files() {
        for file in ["run", "play", "--execute", "-skipToIIS", "other_game_scarlett_master.exe"] {
            assert!(super::explain("flint-packtool", &[file.into()], |path| path == file).is_none());
        }
        assert!(super::explain("flint-packtool", &["game_scarlett_master.exe".into()], |_| true).is_some());
        assert!(super::explain("flint-shadermaker", &["run".into()], |_| true).is_some());
    }

    #[test]
    fn tool_commands_and_unrelated_errors_keep_their_own_behavior() {
        let tool = env!("CARGO_BIN_NAME");
        assert!(explain_wrong_program(tool, &[]).is_none());
        for arg in ["help", "--help", "unknown", "render.pack"] {
            assert!(explain_wrong_program(tool, &[arg.into()]).is_none());
        }
        let commands: &[&str] = match tool {
            "flint-shadermaker" => &["make", "settings", "work", "pairs", "stage", "fetch", "has"],
            "flint-packtool" => &["list", "check", "unpack", "pack", "join", "build"],
            _ => unreachable!(),
        };
        for command in commands {
            for value in ["game_scarlett_master.exe", "--execute", "-skipToIIS"] {
                let args = [command.to_string(), "render.pack".into(), value.into()];
                assert!(explain_wrong_program(tool, &args).is_none());
                assert!(explain_wrong_program(tool, &[command.to_string(), value.into()]).is_none());
            }
        }
    }
}

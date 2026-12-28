//! The words of `trunk help`, what a mistyped command was meant to be, and what a shell can complete.
use crate::{
    error::{Error, Result},
    formats,
    project::Project,
    screen::{self, table},
};
use std::path::Path;

pub(crate) struct Command {
    /// How it is written, and what that does.
    lines: &'static [(&'static str, &'static str)],
    /// What else there is to know, if anything.
    more: &'static str,
    example: &'static str,
}

impl Command {
    fn name(&self) -> &'static str {
        self.lines[0].0.split(' ').next().expect("a word")
    }
}

const fn command(
    lines: &'static [(&'static str, &'static str)],
    more: &'static str,
    example: &'static str,
) -> Command {
    Command {
        lines,
        more,
        example,
    }
}

const SHARING: &[Command] = &[
    command(
        &[("clone [--branch NAME] [--without-large] PROJECT [FOLDER]", "Copy a project to this computer")],
        "PROJECT is the short name in the project's web address. When the connection drops, run it again: it goes on where it stopped.\n--without-large leaves files of 8.4 MB or more in the cloud until you ask for them with trunk get.",
        "trunk clone mounting-flange",
    ),
    command(
        &[("sync [--merge]", "Pull, then push")],
        "",
        "trunk sync",
    ),
    command(
        &[
            ("push [NAME] [--force]", "Send your branch to the project"),
            ("push --tags", "Send your tags"),
            ("push --delete BRANCH", "Delete a branch on the project"),
        ],
        "NAME is one of your branches. A name that no branch here has is what your current branch is called on the project, which gets a new branch.\n--force replaces the branch on the project, but only if it is still what you last saw.\nWhen the connection drops, run it again: large files go on where they stopped.",
        "trunk push drop-test",
    ),
    command(
        &[("pull [--merge]", "Bring the project's version of this branch here")],
        "When you and the project both moved on, it stops and says what would happen. --merge combines both.\nWhen the connection drops, run it again: large files go on where they stopped.",
        "trunk pull --merge",
    ),
    command(
        &[
            ("compare", "This computer next to the cloud: what you would push and pull"),
            ("compare cloud [FILE]", "The same line by line, for your files as they are now"),
            ("compare BASE HEAD", "List the files that differ between two revisions"),
        ],
        "A branch of the project is called trunk/NAME.",
        "trunk compare main trunk/main",
    ),
    command(
        &[("get [FILE...]", "Bring large files that are only in the cloud")],
        "Without a name it brings all of them. trunk status lists them.",
        "trunk get meshes/housing.stl",
    ),
    command(
        &[("offload FILE...", "Leave large files in the cloud and free their space here")],
        "Only files of 8.4 MB or more that are committed and pushed. They stay a part of the project.",
        "trunk offload results/sweep.csv",
    ),
    command(
        &[("fetch", "Look at the cloud without changing your files")],
        "",
        "trunk fetch",
    ),
    command(
        &[("link PROJECT", "Connect this folder to a project. Its files come, and yours stay")],
        "",
        "trunk link mounting-flange",
    ),
    command(
        &[("open [PATH]", "Open the project, or one of its files, on the website")],
        "",
        "trunk open Boards/amp.kicad_pcb",
    ),
    command(
        &[
            ("project list [--search TEXT]", "Your projects on the website"),
            ("project open PROJECT", "Look at one of them"),
            ("project branches PROJECT", "The branches of its simulations"),
            ("project files PROJECT", "The files it has on the website"),
        ],
        "",
        "trunk project list --search flange",
    ),
    command(
        &[
            ("auth login", "Sign in"),
            ("auth status", "Who is signed in"),
            ("auth logout", "Sign out"),
        ],
        "trunk auth login opens the website, where you approve this computer. trunk auth login --username NAME asks for your password here.",
        "trunk auth login",
    ),
    command(
        &[("doctor", "What is wrong when something does not work, and what to do")],
        "",
        "trunk doctor",
    ),
    command(
        &[("update --check", "Whether there is a newer Trunk")],
        "",
        "trunk update --check",
    ),
];

const LOCAL: &[Command] = &[
    command(&[("init", "Start a project in this folder")], "", "trunk init"),
    command(
        &[("identity NAME EMAIL", "Say who your revisions are credited to")],
        "",
        "trunk identity \"Ari Lin\" ari@example.org",
    ),
    command(
        &[("status", "Your branch, your changes, and what is not shared yet")],
        "The first letter is what the next revision has already, the second what only your files have: M changed, A added, D deleted, R renamed, ?? new.\nLarge files that are not on this computer are listed at the end. They are a part of the revision all the same.",
        "trunk status",
    ),
    command(
        &[
            ("commit -m TEXT", "Save every change as a revision"),
            ("commit --staged -m TEXT", "Save only what you chose with trunk add"),
        ],
        "--accept goes on when an edited file has something that its design cannot keep.\nFiles of 8.4 MB or more are saved beside the history, and it says how much of each is new.",
        "trunk commit -m \"Wider bore\"",
    ),
    command(
        &[("undo", "Take back the last revision if it was not pushed, and keep the files")],
        "",
        "trunk undo",
    ),
    command(
        &[("revert REVISION", "Make a new revision that reverses an earlier one, pushed or not")],
        "What later revisions changed in other places stays.",
        "trunk revert 3f2c9ab",
    ),
    command(
        &[
            ("add FILE...", "Choose what the next revision has"),
            ("add --plain FILE...", "Keep a file as it is and not as a part of its design"),
        ],
        "",
        "trunk add Boards/amp.kicad_pcb",
    ),
    command(
        &[
            ("restore --staged FILE...", "Take files out of the next revision"),
            ("restore --worktree -- FILE...", "Discard your changes to files"),
            ("restore --source REVISION -- FILE...", "Bring files back from an earlier revision"),
        ],
        "",
        "trunk restore --source v1.2 -- Boards/amp.kicad_pcb",
    ),
    command(
        &[("diff [--staged]", "Show your changes line by line")],
        "",
        "trunk diff",
    ),
    command(
        &[("log [REVISION] [-n N]", "List revisions")],
        "",
        "trunk log -n 5",
    ),
    command(
        &[("show REVISION", "Look at one revision")],
        "",
        "trunk show HEAD",
    ),
    command(
        &[
            ("branch [NAME [START]]", "List branches, or make one"),
            ("branch -m OLD NEW", "Rename a branch of this copy"),
            ("branch -d NAME", "Delete a branch of this copy"),
        ],
        "",
        "trunk branch wide-bore main",
    ),
    command(
        &[("switch NAME", "Move to another branch")],
        "",
        "trunk switch wide-bore",
    ),
    command(
        &[
            ("merge NAME", "Combine another branch into this one"),
            ("merge --continue", "Finish a merge after its conflicts are settled"),
            ("merge --abort", "Go back to before the merge"),
        ],
        "",
        "trunk merge wide-bore",
    ),
    command(
        &[("resolve FILE... [--mine|--cloud|--both]", "Settle files after a conflict, as they are or as one side has them")],
        "--both keeps the other version beside yours. Nobody can combine two versions of a large file, so choose one or keep both.",
        "trunk resolve Boards/amp.kicad_pcb --mine",
    ),
    command(
        &[
            ("stash push -m TEXT", "Put your changes aside"),
            ("stash list", "What you put aside"),
            ("stash pop", "Bring the last ones back"),
        ],
        "",
        "trunk stash push -m \"Fixture edits\"",
    ),
    command(
        &[
            ("tag", "List tags"),
            ("tag -a NAME -m TEXT [REVISION]", "Mark a revision"),
        ],
        "",
        "trunk tag -a v1.2 -m \"Approved flange\"",
    ),
    command(
        &[("export-file REVISION FILE --output NEW", "Save one file from a revision")],
        "",
        "trunk export-file v1.2 Boards/amp.kicad_pcb --output old.kicad_pcb",
    ),
    command(
        &[("archive REVISION --output NEW.zip", "Save a whole revision as a ZIP")],
        "",
        "trunk archive v1.2 --output flange-v1.2.zip",
    ),
    command(
        &[("run -- PROGRAM [ARGUMENTS]", "Run a simulator in the project's folder")],
        "The program reads the settings that lie in the folder, as when you start it there yourself. A project of somebody else can bring some: for ngspice look at .spiceinit first.",
        "trunk run -- ngspice -b -r sweep.raw lowpass.cir",
    ),
    command(
        &[
            ("formats", "Which files a design becomes on this computer"),
            ("formats set KIND TYPE [--everywhere]", "Choose another type, here or in all your projects"),
            ("formats engine [never|auto]", "Get the 3D converter now, never, or when a model needs it"),
            ("formats all", "Every file type the website can open and compare"),
            ("formats FILE", "What the website can do with a file"),
        ],
        "",
        "trunk formats set circuit cir",
    ),
    command(
        &[("convert", "Take large files out of revisions that you have not pushed")],
        "Files of 8.4 MB or more travel beside the history. One that an older Trunk or Git saved inside it stays there, and stops a push when it has more than 100 MB. This makes your own revisions anew without it. Your files do not change.",
        "trunk convert",
    ),
    command(
        &[("reflog", "Where you have been")],
        "",
        "trunk reflog",
    ),
    command(
        &[("fsck", "Whether everything is intact")],
        "",
        "trunk fsck",
    ),
    command(
        &[("completions SHELL", "Let bash, zsh, fish or powershell complete commands and names")],
        "bash: add  source <(trunk completions bash)  to ~/.bashrc.\nzsh: add  source <(trunk completions zsh)  to ~/.zshrc, after compinit.\nfish: trunk completions fish > ~/.config/fish/completions/trunk.fish\nPowerShell: add  trunk completions powershell | Out-String | Invoke-Expression  to $PROFILE.",
        "trunk completions bash",
    ),
];

const SHELLS: [&str; 4] = ["bash", "zsh", "fish", "powershell"];

fn all() -> impl Iterator<Item = &'static Command> {
    SHARING.iter().chain(LOCAL)
}

/// Every command, one line each.
pub(crate) fn overview() -> String {
    let lines = |commands: &'static [Command]| {
        let rows = commands.iter().flat_map(|c| c.lines);
        table(rows.copied(), screen::width())
    };
    format!(
        "Trunk • Version control for engineering designs and simulation results\n\
        Usage: trunk [-C FOLDER] COMMAND [OPTIONS]\n\n\
        Share with Eng Academi\n{}\n\
        On this computer, without an account or a network\n{}\n\
        trunk help COMMAND says more about one, with an example.\n\
        Add --json to a command to get its answer as data.\n\
        Exit codes: 0 done, 1 failed, 2 wrong usage, 3 sign in needed, 4 conflict or out of date, 5 offline or busy\n",
        lines(SHARING),
        lines(LOCAL)
    )
}

/// One command, with an example.
pub(crate) fn about(name: &str) -> Result<String> {
    let name = if name == "checkout" { "switch" } else { name };
    let command = all()
        .find(|command| command.name() == name)
        .ok_or_else(|| unknown(name))?;
    let lines = command.lines.iter().map(|(usage, words)| (*usage, *words));
    let mut text = table(lines, screen::width());
    if !command.more.is_empty() {
        text.push_str(&format!("\n{}\n", command.more));
    }
    text.push_str(&format!("\nExample\n  {}\n", command.example));
    Ok(text)
}

pub(crate) fn unknown(name: &str) -> Error {
    let known = all().map(|command| command.name().to_owned());
    let name = crate::project::plain(name);
    Error::usage(match closest(&name, known) {
        Some(meant) => format!("{name} is not a Trunk command. Did you mean trunk {meant}?"),
        None => format!("{name} is not a Trunk command. Run trunk help to see them all."),
    })
}

/// A command that exists, written another way than it can be.
pub(crate) fn misused(name: &str) -> Error {
    match all().find(|command| command.name() == name) {
        Some(command) => {
            let ways: Vec<String> = command
                .lines
                .iter()
                .map(|(usage, _)| format!("trunk {usage}"))
                .collect();
            Error::usage(format!("Usage: {}", ways.join(" | ")))
        }
        None => unknown(name),
    }
}

/// How many letters have to be added, removed, changed or swapped to get from one word to the other.
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut rows = vec![(0..=b.len()).collect::<Vec<_>>()];
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let same = usize::from(a[i - 1] != b[j - 1]);
            let mut least = (rows[i - 1][j] + 1)
                .min(row[j - 1] + 1)
                .min(rows[i - 1][j - 1] + same);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                least = least.min(rows[i - 2][j - 2] + 1);
            }
            row.push(least);
        }
        rows.push(row);
    }
    rows[a.len()][b.len()]
}

/// The one of these names that somebody meant who typed another, if it is that close. Names that differ in a number only
/// are different on purpose.
pub(crate) fn closest(typed: &str, known: impl Iterator<Item = String>) -> Option<String> {
    let most = (typed.chars().count() / 3).clamp(1, 3);
    let letters = |name: &str| name.replace(|c: char| c.is_ascii_digit(), "");
    known
        .filter(|name| letters(name) != letters(typed))
        .map(|name| (distance(typed, &name), name))
        .filter(|(far, _)| *far <= most)
        .min()
        .map(|(_, name)| name)
}

/// A script for one shell. All of them ask `trunk complete` for the words, so that branches and files are the ones here.
pub(crate) fn completions(shell: &str) -> Result<&'static str> {
    match shell {
        "bash" => Ok(include_str!("completions/trunk.bash")),
        "zsh" => Ok(include_str!("completions/trunk.zsh")),
        "fish" => Ok(include_str!("completions/trunk.fish")),
        "powershell" => Ok(include_str!("completions/trunk.ps1")),
        _ => Err(misused("completions")),
    }
}

/// The words that can follow, for the last one that somebody began to type. None means names of files.
pub(crate) fn complete(cwd: &Path, words: &[&str]) -> Vec<String> {
    let Some((begun, before)) = words.split_last() else {
        return Vec::new();
    };
    let mut found: Vec<String> = match before {
        [] => all().map(|command| command.name().to_owned()).collect(),
        ["help"] => all().map(|command| command.name().to_owned()).collect(),
        ["completions"] => SHELLS.map(str::to_owned).to_vec(),
        [name, rest @ ..] => after(cwd, name, rest),
    };
    found.retain(|word| word.starts_with(begun));
    found.sort();
    found.dedup();
    found
}

fn after(cwd: &Path, name: &str, rest: &[&str]) -> Vec<String> {
    let Some(command) = all().find(|command| command.name() == name) else {
        return Vec::new();
    };
    // Whatever is written in small letters or with dashes is typed as it stands: options, `list`, `cloud`.
    let mut found: Vec<String> = Vec::new();
    for (usage, _) in command.lines {
        let words = usage.split([' ', '|', '[', ']']).skip(1);
        let literal = |word: &&str| {
            word.starts_with("--") && word.len() > 2
                || rest.is_empty()
                    && !word.is_empty()
                    && word.chars().all(|c| c.is_ascii_lowercase())
        };
        found.extend(words.filter(literal).map(str::to_owned));
    }
    if let ("formats", ["set", before @ ..]) = (name, rest) {
        found.extend(formats::choices(before));
    }
    let Ok(project) = Project::open(cwd) else {
        return found;
    };
    let branches = |shared: bool| {
        let here = project.branches().unwrap_or_default();
        let there = shared.then(|| project.shared_branches().unwrap_or_default());
        let there = there
            .into_iter()
            .flatten()
            .map(|b| format!("trunk/{}", b.name));
        here.into_iter()
            .map(|b| b.name)
            .chain(there)
            .collect::<Vec<_>>()
    };
    match (name, rest) {
        ("switch", []) | ("branch", ["-d" | "-m"]) | ("push", [] | ["--delete"]) => {
            found.extend(branches(false))
        }
        ("merge" | "log" | "show" | "revert" | "archive" | "export-file", [])
        | ("compare", [] | [_])
        | ("restore", ["--source"])
        | ("branch", [_]) => found.extend(branches(true)),
        ("get", _) => {
            let away = project.away().unwrap_or_default();
            found.extend(away.iter().filter_map(|f| project.path_to(cwd, &f.path)));
        }
        ("add" | "resolve", _)
        | ("restore", ["--staged" | "--worktree", ..])
        | ("compare", ["cloud", ..]) => {
            let files = project.files(true).unwrap_or_default();
            let names = files.iter().filter_map(|f| project.path_to(cwd, &f.path));
            found.extend(names);
        }
        _ => {}
    }
    found
}

//! The program of Machine store. The machines are in the index of this computer, which the daemon keeps
//! (`sw8shop machine`). Each project keeps in `.sw8shop/data/machines/on.json` the ids of those that its
//! agents use. An id ends with its machine, so a removal takes the machine from every project, and one
//! added again is new. A remote sw8shop has the id of its instance on every computer, so it stays on
//! after the project moves. An action reads `{"input": [words...]}` and prints JSON.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    fs::{self, OpenOptions},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use sw8_platform::folder::Folder;

const FOLDER: [&str; 3] = [".sw8shop", "data", "machines"];
const FILE: &str = "on.json";
/// sh stops at `exit`, and PowerShell takes the part after the form feed, see `READ`.
const VALUES: &str = concat!(include_str!("values.sh"), "exit\n\x0c", include_str!("values.ps1"));
const READ: &str = "iex ([Console]::In.ReadToEnd() -split [char]12)[1]";
const POWERSHELL: [&str; 4] = ["powershell", "-NoProfile", "-NonInteractive", "-Command"];
/// Nothing can ask the user, nothing accepts a new host key, and nothing but our one command goes through
/// the connection.
const SSH: [&str; 8] = [
    "BatchMode=yes",
    "StrictHostKeyChecking=yes",
    "UpdateHostKeys=no",
    "ClearAllForwardings=yes",
    "PermitLocalCommand=no",
    "RemoteCommand=none",
    "LogLevel=ERROR",
    "ConnectTimeout=5",
];
/// A machine that writes without end would fill the memory.
const MOST_VALUES: u64 = 64 << 10;
/// The daemon ends a `slow` action after 30 seconds, and its text would not name the machine. A Windows computer
/// needs up to 10 seconds for its first look after a pause. ConnectTimeout counts for each address of a
/// name, and a .local name often has four.
const LONGEST_LOOK: Duration = Duration::from_secs(25);

/// The programs that the actions run, and how long a machine may take. Tests replace them.
#[derive(Clone)]
struct Programs {
    sw8shop: PathBuf,
    ssh: PathBuf,
    longest_look: Duration,
}

/// Which machines the project's agents use.
#[derive(Serialize, Deserialize)]
// A field that this program does not know would be lost at the next save.
#[serde(deny_unknown_fields)]
struct On {
    this_computer: bool,
    machines: Vec<String>,
}

impl Default for On {
    fn default() -> On {
        On { this_computer: true, machines: vec![] }
    }
}

/// An entry of the index, as `sw8shop --json machine ls` prints it.
#[derive(Deserialize)]
struct Entry {
    id: String,
    ssh: String,
    name: Option<String>,
    called: Option<String>,
    kind: String,
}

#[derive(Serialize)]
struct Machine {
    /// `this_computer`, `remote_sw8shop` or `ssh_host`.
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ssh: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// What the machine calls itself. `name` is only from the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    called: Option<String>,
    /// Nothing without a project.
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<bool>,
}

#[derive(Serialize, Default)]
struct Values {
    memory_total: Option<f64>,
    memory_used: Option<f64>,
    cores: Option<f64>,
    /// Percent of all cores.
    cpu_use: Option<f64>,
    gpus: Vec<Gpu>,
    disk_total: Option<f64>,
    disk_used: Option<f64>,
}

#[derive(Serialize)]
struct Gpu {
    name: String,
    #[serde(rename = "use")]
    used: Option<f64>,
    memory_total: Option<f64>,
    memory_used: Option<f64>,
}

fn main() {
    let action = std::env::args().nth(1).unwrap_or_default();
    let programs = Programs { sw8shop: "sw8shop".into(), ssh: "ssh".into(), longest_look: LONGEST_LOOK };
    let mut stdin = String::new();
    let out = io::stdin()
        .read_to_string(&mut stdin)
        .map_err(|e| format!("the input: {e}"))
        .and_then(|_| ask(&stdin))
        .and_then(|(root, words)| run(&programs, root, &action, &words));
    match out {
        Ok(text) if io::stdout().write_all(text.as_bytes()).is_ok() => {}
        Ok(_) => std::process::exit(1),
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(1);
        }
    }
}

/// The folder of the project, or none for the whole computer, and the words. `sw8shop addon run machines ACTION
/// WORDS...` gives a list of words, and the panel sends the same.
fn ask(stdin: &str) -> Result<(Option<&'static Path>, Vec<String>), String> {
    let request: Value = serde_json::from_str(stdin).map_err(|e| format!("the input is not JSON: {e}"))?;
    let words = match &request["input"] {
        Value::Null => Some(vec![]),
        Value::Array(words) => words.iter().map(|word| word.as_str().map(str::to_owned)).collect(),
        _ => None,
    };
    let root = (request["computer"] != true).then(|| Path::new("."));
    Ok((root, words.ok_or("the input must be a list of words")?))
}

fn run(programs: &Programs, root: Option<&Path>, action: &str, words: &[String]) -> Result<String, String> {
    let target = words.first().map(String::as_str);
    if action == "values" {
        // A machine that cannot be read is an answer too, not a failed action.
        return match values(programs, target) {
            Ok(values) => show(&values),
            Err(error) => show(&serde_json::json!({ "error": error })),
        };
    }
    let Some(root) = root else {
        match action {
            "all" => {}
            "add" | "remove" | "rename" => drop(machine(programs, action, words)?),
            _ => return Err(format!("{action:?} needs a project")),
        }
        return show(&machines(index(programs)?, None));
    };
    let folder = folder(root)?;
    take_ssh_store(programs, root, &folder)?;
    match action {
        "list" | "all" => {}
        "add" => switch(&folder, Some(&add(programs, words)?.id), true)?,
        "remove" | "rename" => drop(machine(programs, action, words)?),
        "on" | "off" => {
            let id = match target {
                None => None,
                Some(target) => Some(find(programs, target)?),
            };
            switch(&folder, id.as_deref(), action == "on")?;
        }
        _ => return Err(format!("there is no action {action:?}")),
    }
    let mut machines = machines(index(programs)?, Some(&load(&folder)?));
    // Agents call these two, and get only the machines that the project uses.
    if matches!(action, "list" | "add") {
        machines.retain(|m| m.on == Some(true));
    }
    show(&machines)
}

fn index(programs: &Programs) -> Result<Vec<Entry>, String> {
    serde_json::from_str(&sw8shop(programs, &["machine", "ls"])?)
        .map_err(|e| format!("sw8shop machine ls: {e}"))
}

/// The id of a machine by its target or its id, as `sw8shop machine` finds it.
fn find(programs: &Programs, target: &str) -> Result<String, String> {
    let found = index(programs)?.into_iter().find(|e| e.ssh == target || e.id == target);
    found.map(|e| e.id).ok_or_else(|| format!("no machine {target}. See: sw8shop machine ls"))
}

/// This computer first, then the index.
fn machines(index: Vec<Entry>, on: Option<&On>) -> Vec<Machine> {
    let here = Machine {
        kind: "this_computer".into(),
        ssh: None,
        name: None,
        called: None,
        on: on.map(|on| on.this_computer),
    };
    let index = index.into_iter().map(|e| Machine {
        on: on.map(|on| on.machines.contains(&e.id)),
        kind: e.kind,
        ssh: Some(e.ssh),
        name: e.name,
        called: e.called,
    });
    [here].into_iter().chain(index).collect()
}

fn add(programs: &Programs, words: &[String]) -> Result<Entry, String> {
    serde_json::from_str(&machine(programs, "add", words)?).map_err(|e| format!("sw8shop machine add: {e}"))
}

/// A project of SSH store, the addon before this one, has its addresses in `hosts.json`. The first run here
/// makes them machines that the project uses.
fn take_ssh_store(programs: &Programs, root: &Path, folder: &Path) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Host {
        address: String,
        name: Option<String>,
    }
    if folder.join(FILE).exists() {
        return Ok(());
    }
    let old = root.join(".sw8shop/data/ssh/hosts.json");
    let at = |e: &dyn std::fmt::Display| format!("{}: {e}", old.display());
    let text = match fs::read_to_string(&old) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(at(&e)),
    };
    let hosts: Vec<Host> = serde_json::from_str(&text).map_err(|e| at(&e))?;
    let mut ids = vec![];
    // ssh reaches no host by a name with other characters, and the index refuses it.
    for host in hosts.into_iter().filter(|host| host.address.is_ascii()) {
        ids.push(add(programs, &[host.address].into_iter().chain(host.name).collect::<Vec<_>>())?.id);
    }
    locked(folder, || match folder.join(FILE).exists() {
        true => Ok(()),
        false => save(folder, &On { machines: ids, ..On::default() }),
    })
}

/// `sw8shop machine VERB -- TARGET [NAME...]`, which prints the entry.
fn machine(programs: &Programs, verb: &str, words: &[String]) -> Result<String, String> {
    let [target, name @ ..] = words else { return Err(format!("{verb} takes TARGET [NAME]")) };
    let args = ["machine", verb, "--", target].into_iter().chain(name.iter().map(String::as_str));
    sw8shop(programs, &args.collect::<Vec<_>>())
}

fn sw8shop(programs: &Programs, args: &[&str]) -> Result<String, String> {
    let out = sw8_platform::no_window(&mut Command::new(&programs.sw8shop))
        .arg("--json")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run sw8shop: {e}"))?;
    match out.status.success() {
        true => Ok(String::from_utf8_lossy(&out.stdout).into_owned()),
        false => {
            let said = String::from_utf8_lossy(&out.stderr);
            // With `--json` its error is JSON too.
            let error: Option<Value> = serde_json::from_str(&said).ok();
            let message = error.as_ref().and_then(|e| e["error"]["message"].as_str());
            Err(message.unwrap_or(said.trim()).to_owned())
        }
    }
}

/// `None` is this computer.
fn switch(folder: &Path, id: Option<&str>, on: bool) -> Result<(), String> {
    locked(folder, || {
        let mut list = load(folder)?;
        match id {
            None => list.this_computer = on,
            Some(id) => {
                list.machines.retain(|known| known != id);
                if on {
                    list.machines.push(id.into());
                }
            }
        }
        save(folder, &list)
    })
}

fn locked(folder: &Path, change: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    // Two runs can change it at the same time, and one would lose the other's change.
    let failed = |e| format!("cannot lock {}: {e}", folder.display());
    let locked = Folder::open(folder).map_err(failed)?;
    let _lock = locked.lock().map_err(failed)?;
    change()
}

/// `None` is this computer.
fn values(programs: &Programs, target: Option<&str>) -> Result<Values, String> {
    let mut command = match target {
        None if cfg!(windows) => {
            let mut powershell = Command::new(POWERSHELL[0]);
            powershell.args(&POWERSHELL[1..]).arg(READ);
            powershell
        }
        None => Command::new("sh"),
        Some(target) => {
            let mut ssh = Command::new(&programs.ssh);
            // No terminal, no agent and no X11.
            ssh.args(["-T", "-a", "-x"]).args(SSH.iter().flat_map(|option| ["-o", option]));
            // cmd of Windows runs the middle and stops at `rem`, every other shell runs `sh`.
            let line =
                format!("echo ' >nul & {} \"{READ}\" & rem '>/dev/null; exec sh", POWERSHELL.join(" "));
            ssh.args(["--", target, &line]);
            ssh
        }
    };
    let mut child = sw8_platform::no_window(&mut command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot start {:?}: {e}", command.get_program()))?;
    // A machine does not have to read it.
    let _ = child.stdin.take().map(|mut stdin| stdin.write_all(VALUES.as_bytes()));
    // Both at once: a full pipe of one would stop the other.
    let (out, said) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let end = Instant::now() + programs.longest_look;
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(status) => break status,
            None if Instant::now() < end => thread::sleep(Duration::from_millis(20)),
            None => {
                let _ = child.kill();
                return Err(format!("no answer in {} seconds", programs.longest_look.as_secs()));
            }
        }
    };
    let ((out, read), (said, _)) = (out.join().unwrap_or_default(), said.join().unwrap_or_default());
    // A terminal that shows the error would act on a control character.
    let said: String = said.trim().chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    // ssh names the target first, which the caller knows.
    let said = target.and_then(|t| said.strip_prefix(&format!("{t}: "))).unwrap_or(&said).to_owned();
    if !status.success() || !read {
        return Err(if said.is_empty() { status.to_string() } else { said });
    }
    let values = parse(&out);
    match values.memory_total.or(values.disk_total) {
        Some(_) => Ok(values),
        None => Err(format!("the machine gave no values. {said}").trim().into()),
    }
}

/// Reads a pipe on its own thread: the text, and whether that went without an error.
fn drain(pipe: Option<impl Read + Send + 'static>) -> thread::JoinHandle<(String, bool)> {
    thread::spawn(move || {
        let mut text = vec![];
        let read = pipe.map(|pipe| pipe.take(MOST_VALUES).read_to_end(&mut text));
        (String::from_utf8_lossy(&text).into_owned(), read.is_none_or(|r| r.is_ok()))
    })
}

/// The lines of values.sh and values.ps1. Another line, such as the greeting of a shell, does not count.
fn parse(text: &str) -> Values {
    let number = |word: &str| word.parse::<f64>().ok().filter(|n| n.is_finite());
    let mut values = Values::default();
    for line in text.lines() {
        let Some((key, value)) = line.trim().split_once(' ') else { continue };
        let slot = match key {
            "memory_total" => &mut values.memory_total,
            "memory_used" => &mut values.memory_used,
            "cores" => &mut values.cores,
            "cpu_use" => &mut values.cpu_use,
            "disk_total" => &mut values.disk_total,
            "disk_used" => &mut values.disk_used,
            "gpu" => {
                let mut words = value.splitn(4, ' ');
                let mut next = || words.next().and_then(number);
                let (used, memory_total, memory_used) = (next(), next(), next());
                let name = words.next().unwrap_or_default().trim().to_owned();
                values.gpus.push(Gpu { name, used, memory_total, memory_used });
                continue;
            }
            _ => continue,
        };
        *slot = number(value.trim());
    }
    values
}

/// Each part must be a real folder: the project can come from another computer, and a link could
/// lead out of it.
fn folder(root: &Path) -> Result<PathBuf, String> {
    let mut path = root.to_owned();
    for part in FOLDER {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(info) if info.is_dir() => {}
            Ok(_) => return Err(format!("{} must be a folder, not a link or a file", path.display())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::create_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(path)
}

fn load(folder: &Path) -> Result<On, String> {
    let path = folder.join(FILE);
    let at = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| at(&e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(On::default()),
        Err(e) => Err(at(&e)),
    }
}

/// A new file, then a rename: a reader never sees half of it, and a link in its place is replaced,
/// not followed.
fn save(folder: &Path, on: &On) -> Result<(), String> {
    let (new, path) = (folder.join(".on.json.new"), folder.join(FILE));
    let at = |e: io::Error| format!("{}: {e}", path.display());
    // What an earlier run left. The lock keeps other runs out.
    let _ = fs::remove_file(&new);
    let mut file = OpenOptions::new().write(true).create_new(true).open(&new).map_err(at)?;
    file.write_all(show(on)?.as_bytes()).map_err(at)?;
    file.sync_all().map_err(at)?;
    fs::rename(&new, &path).map_err(at)
}

fn show(value: &impl Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map(|text| text + "\n").map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_come_from_the_lines_of_the_scripts() {
        assert_eq!(VALUES.matches('\x0c').count(), 1, "only the form feed between the scripts");
        let text = "Welcome!\r\nmemory_total 16\r\ncpu_use x\r\ngpu 7 - 3 Example GPU\r\ngpu - - -\r\n";
        let values = parse(text);
        assert_eq!((values.memory_total, values.cpu_use, values.disk_total), (Some(16.0), None, None));
        let gpus: Vec<_> =
            values.gpus.iter().map(|g| (g.name.as_str(), g.used, g.memory_total, g.memory_used)).collect();
        assert_eq!(gpus, [("Example GPU", Some(7.0), None, Some(3.0)), ("", None, None, None)]);
    }

    /// A fake sw8shop with three machines in its index, and a fake ssh that runs the command here.
    #[cfg(unix)]
    #[test]
    fn the_agents_get_the_machines_that_the_project_uses() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = std::env::temp_dir().join(format!("sw8-machines-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let program = |name: &str, text: &str| {
            let path = root.join(name);
            fs::write(&path, format!("#!/bin/sh\n{text}")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            path
        };
        let index = r#"[{"id":"id-me@studio","kind":"remote_sw8shop","name":"Studio","ssh":"me@studio"},
            {"id":"id-build","kind":"ssh_host","name":"Build","called":"build-01","ssh":"build"},
            {"id":"id-locked","kind":"ssh_host","ssh":"locked"}]"#;
        let calls = root.join("calls");
        let sw8shop = format!(
            "case $3 in ls) echo '{index}' ;; add) echo '{{\"id\":\"id-'$5'\",\"kind\":\"ssh_host\",\"ssh\":\"'$5'\"}}' ;; \
             *) echo \"$*\" >> '{}' ;; esac",
            calls.display()
        );
        let ssh = r#"for last; do :; done
            case " $* " in *" -- locked "*) echo 'locked: Permission denied (publickey).' >&2; exit 255 ;; esac
            case " $* " in *" -- asleep "*) exec sleep 30 ;; esac
            exec sh -c "$last""#;
        let programs = Programs {
            sw8shop: program("sw8shop", &sw8shop),
            ssh: program("ssh", ssh),
            longest_look: LONGEST_LOOK,
        };
        let run = |action: &str, words: &[&str]| {
            let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
            run(&programs, Some(&root), action, &words)
                .map(|out| serde_json::from_str::<Value>(&out).unwrap())
        };
        let here = serde_json::json!({"kind": "this_computer", "on": true});
        // The addresses of SSH store become machines that the project uses, once.
        fs::create_dir_all(root.join(".sw8shop/data/ssh")).unwrap();
        let old = r#"[{"address": "old", "name": "Old box"}, {"address": "bücher"}]"#;
        fs::write(root.join(".sw8shop/data/ssh/hosts.json"), old).unwrap();
        assert_eq!(run("list", &[]).unwrap(), serde_json::json!([here]));
        run("add", &["build", "Build"]).unwrap();
        // A machine counts only while the index has it, for example after a removal in another project.
        let used = run("add", &["far"]).unwrap();
        let build = serde_json::json!({"kind": "ssh_host", "ssh": "build", "name": "Build", "called": "build-01", "on": true});
        assert_eq!(used, serde_json::json!([here, build]));
        let all = run("off", &[]).unwrap();
        let kinds: Vec<_> =
            all.as_array().unwrap().iter().map(|m| (m["ssh"].as_str(), m["on"].as_bool())).collect();
        assert_eq!(
            kinds,
            [
                (None, Some(false)),
                (Some("me@studio"), Some(false)),
                (Some("build"), Some(true)),
                (Some("locked"), Some(false))
            ]
        );
        assert_eq!(run("list", &[]).unwrap(), serde_json::json!([build]));
        run("on", &["id-me@studio"]).unwrap();
        run("off", &["me@studio"]).unwrap();
        assert!(run("on", &["nowhere"]).unwrap_err().starts_with("no machine nowhere"));
        // Only ids: no address or login lies in the project's files.
        let file = fs::read_to_string(root.join(".sw8shop/data/machines/on.json")).unwrap();
        let file: Value = serde_json::from_str(&file).unwrap();
        assert_eq!(
            file,
            serde_json::json!({"this_computer": false, "machines": ["id-old", "id-build", "id-far"]})
        );
        run("rename", &["build", "New", "name"]).unwrap();
        run("remove", &["build"]).unwrap();
        let calls = fs::read_to_string(&calls).unwrap();
        assert_eq!(calls, "--json machine rename -- build New name\n--json machine remove -- build\n");
        // This computer, and a machine over ssh, both through values.sh.
        for target in [&[][..], &["build"]] {
            assert!(run("values", target).unwrap()["memory_total"].as_f64().unwrap() > 0.0, "{target:?}");
        }
        assert_eq!(
            run("values", &["locked"]).unwrap(),
            serde_json::json!({"error": "Permission denied (publickey)."})
        );
        // Without a project nothing says which machines are on, and nothing asks for a folder.
        let all: Value = serde_json::from_str(&super::run(&programs, None, "all", &[]).unwrap()).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 4);
        assert!(all.as_array().unwrap().iter().all(|m| m.get("on").is_none()));
        assert!(super::run(&programs, None, "on", &["build".into()]).is_err());
        // A machine that does not answer holds its read only for the limit.
        let start = Instant::now();
        let hasty = Programs { longest_look: Duration::from_secs(1), ..programs.clone() };
        assert_eq!(values(&hasty, Some("asleep")).err().unwrap(), "no answer in 1 seconds");
        assert!(start.elapsed() < Duration::from_secs(3));
        // A link must not lead the list out of the project.
        fs::remove_dir_all(root.join(".sw8shop/data")).unwrap();
        symlink(std::env::temp_dir(), root.join(".sw8shop/data")).unwrap();
        assert!(run("list", &[]).is_err());
        fs::remove_dir_all(&root).unwrap();
    }
}

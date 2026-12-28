//! As IAs instaladas neste PC e a parte do Coolhead na configuração de cada uma.
//!
//! Só a entrada `coolhead` é escrita ou apagada, e antes fica uma cópia do arquivo inteiro.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use toml_edit::{DocumentMut, Item, Table, value};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const ENTRY: &str = "coolhead";
const CLAUDE_PACKAGE: &str = "Claude_pzs8sxrjxfjjc";
const CHATGPT_PACKAGE: &str = "OpenAI.Codex_2p2nqsd0c76g0";
/// Quantas cópias de cada arquivo ficam guardadas.
const COPIES: usize = 5;
const CLI_PATIENCE: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiKind {
    Claude,
    ClaudeCode,
    /// O aplicativo do ChatGPT e o Codex dividem a mesma configuração.
    Codex,
    Openbot,
    Other,
}

/// Onde os programas guardam as coisas deles.
pub struct Places {
    home: PathBuf,
    roaming: PathBuf,
    local: PathBuf,
    claude_code: PathBuf,
    codex: PathBuf,
    programs: Vec<PathBuf>,
    copies: PathBuf,
}

impl Places {
    /// `copies` é a pasta que recebe as cópias de segurança.
    pub fn of_user(copies: PathBuf) -> Option<Self> {
        let folder = |name| {
            std::env::var_os(name)
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
        };
        let home = folder("USERPROFILE")?;
        Some(Self {
            roaming: folder("APPDATA")?,
            local: folder("LOCALAPPDATA")?,
            claude_code: folder("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.clone()),
            codex: folder("CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
            programs: std::env::var_os("PATH")
                .map(|path| std::env::split_paths(&path).collect())
                .unwrap_or_default(),
            copies,
            home,
        })
    }

    /// Nome para mostrar, com `true` quando são dois programas. `None` se não está no PC.
    pub fn find(&self, kind: AiKind) -> Option<(&'static str, bool)> {
        let package = |name: &str| self.local.join("Packages").join(name).is_dir();
        match kind {
            AiKind::Claude => (package(CLAUDE_PACKAGE)
                || self.local.join("AnthropicClaude/claude.exe").is_file())
            .then_some(("Claude (aplicativo)", false)),
            AiKind::ClaudeCode => self.claude_cli().map(|_| ("Claude Code", false)),
            AiKind::Codex => {
                let own = self.local.join("Programs/OpenAI/Codex/bin/codex.exe");
                let codex = own.is_file() || self.program("codex").is_some();
                match (package(CHATGPT_PACKAGE), codex) {
                    (true, true) => Some(("ChatGPT e Codex", true)),
                    (true, false) => Some(("ChatGPT", false)),
                    (false, true) => Some(("Codex", false)),
                    (false, false) => None,
                }
            }
            AiKind::Openbot => self
                .local
                .join("Programs/OpenBot/OpenBot.exe")
                .is_file()
                .then_some(("OpenBot", false)),
            AiKind::Other => Some(("Outra IA", false)),
        }
    }

    fn claude_cli(&self) -> Option<PathBuf> {
        let own = self.home.join(".local/bin/claude.exe");
        if own.is_file() {
            return Some(own);
        }
        self.program("claude")
    }

    fn program(&self, name: &str) -> Option<PathBuf> {
        let npm = self.roaming.join("npm");
        self.programs
            .iter()
            .chain([&npm])
            .flat_map(|folder| ["exe", "cmd"].map(|end| folder.join(format!("{name}.{end}"))))
            .find(|path| path.is_file())
    }

    /// `None` quando quem configura é a pessoa.
    fn config(&self, kind: AiKind) -> Option<PathBuf> {
        const FILE: &str = "claude_desktop_config.json";
        match kind {
            AiKind::Claude => {
                // O Claude da Microsoft Store não usa a pasta que a documentação cita.
                let moved = self
                    .local
                    .join("Claude-Data")
                    .join(CLAUDE_PACKAGE.to_lowercase());
                let store = self
                    .local
                    .join("Packages")
                    .join(CLAUDE_PACKAGE)
                    .join("LocalCache/Roaming/Claude")
                    .join(FILE);
                Some(if moved.is_dir() {
                    moved.join(FILE)
                } else if store.is_file() {
                    store
                } else {
                    self.roaming.join("Claude").join(FILE)
                })
            }
            AiKind::ClaudeCode => Some(self.claude_code.join(".claude.json")),
            AiKind::Codex => Some(self.codex.join("config.toml")),
            AiKind::Openbot | AiKind::Other => None,
        }
    }

    pub fn is_automatic(kind: AiKind) -> bool {
        !matches!(kind, AiKind::Openbot | AiKind::Other)
    }

    /// A configuração desta IA já abre este `coolhead-mcp.exe`?
    pub fn is_configured(&self, kind: AiKind, command: &Path) -> bool {
        self.command(kind)
            .is_some_and(|found| found.eq_ignore_ascii_case(&command.to_string_lossy()))
    }

    fn command(&self, kind: AiKind) -> Option<String> {
        let text = read(&self.config(kind)?).ok()??;
        if kind == AiKind::Codex {
            let document: DocumentMut = text.parse().ok()?;
            let entry = document.get("mcp_servers")?.get(ENTRY)?;
            Some(entry.get("command")?.as_str()?.to_owned())
        } else {
            let root: Value = serde_json::from_str(&text).ok()?;
            let command = root.pointer("/mcpServers/coolhead/command")?;
            Some(command.as_str()?.to_owned())
        }
    }

    pub fn connect(&self, kind: AiKind, command: &Path) -> Result<()> {
        let path = command.to_str().context("caminho estranho")?;
        if self.is_configured(kind, command) {
            return Ok(());
        }
        if kind == AiKind::ClaudeCode {
            // Ele mesmo escreve: o arquivo muda o tempo todo enquanto ele está aberto.
            self.copy(kind)?;
            if self.command(kind).is_some() {
                self.claude(&["mcp", "remove", "--scope", "user", ENTRY])?;
            }
            self.claude(&["mcp", "add", "--scope", "user", ENTRY, "--", path])?;
        } else {
            self.edit(kind, Some(path))?;
        }
        if !self.is_configured(kind, command) {
            bail!("a conexão não ficou gravada");
        }
        Ok(())
    }

    pub fn disconnect(&self, kind: AiKind) -> Result<()> {
        if self.command(kind).is_none() {
            return Ok(());
        }
        if kind == AiKind::ClaudeCode {
            self.copy(kind)?;
            self.claude(&["mcp", "remove", "--scope", "user", ENTRY])?;
        } else {
            self.edit(kind, None)?;
        }
        if self.command(kind).is_some() {
            bail!("a conexão continua gravada");
        }
        Ok(())
    }

    fn claude(&self, arguments: &[&str]) -> Result<()> {
        let program = self.claude_cli().context("não achei o Claude Code")?;
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(&self.home)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()?;
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                if !status.success() {
                    bail!("o Claude Code recusou a mudança");
                }
                return Ok(());
            }
            if start.elapsed() > CLI_PATIENCE {
                let _ = child.kill();
                let _ = child.wait();
                bail!("o Claude Code demorou demais para responder");
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn edit(&self, kind: AiKind, command: Option<&str>) -> Result<()> {
        let path = self.config(kind).context("sem configuração automática")?;
        self.copy(kind)?;
        // Lê de novo na hora de escrever: a IA pode ter mudado o arquivo.
        let old = read(&path)?.unwrap_or_default();
        let new = if kind == AiKind::Codex {
            edit_toml(&old, command)?
        } else {
            edit_json(&old, command)?
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // Se for um atalho para outro lugar, troca o arquivo de verdade, não o atalho.
        let path = path.canonicalize().unwrap_or(path);
        let partial = path.with_extension("coolhead-parcial");
        std::fs::write(&partial, new)?;
        std::fs::rename(&partial, &path).inspect_err(|_| {
            let _ = std::fs::remove_file(&partial);
        })?;
        Ok(())
    }

    fn copy(&self, kind: AiKind) -> Result<()> {
        let path = self.config(kind).context("sem configuração automática")?;
        if !path.is_file() {
            return Ok(());
        }
        std::fs::create_dir_all(&self.copies)?;
        let name = match kind {
            AiKind::Claude => "claude",
            AiKind::ClaudeCode => "claude-code",
            _ => "codex",
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        std::fs::copy(&path, self.copies.join(format!("{name}.{now}.copia")))
            .context("guardar uma cópia da configuração")?;
        let mut old: Vec<PathBuf> = std::fs::read_dir(&self.copies)?
            .filter_map(|entry| Some(entry.ok()?.path()))
            .filter(|path| {
                let file = path.file_name().unwrap_or_default().to_string_lossy();
                file.starts_with(&format!("{name}.")) && file.ends_with(".copia")
            })
            .collect();
        old.sort();
        for path in old.iter().rev().skip(COPIES) {
            let _ = std::fs::remove_file(path);
        }
        Ok(())
    }
}

/// `None` se o arquivo ainda não existe.
fn read(path: &Path) -> Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text.trim_start_matches('\u{feff}').to_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).context("ler a configuração"),
    }
}

fn edit_json(text: &str, command: Option<&str>) -> Result<String> {
    let mut root: Map<String, Value> = if text.trim().is_empty() {
        Map::new()
    } else {
        serde_json::from_str(text).context("a configuração atual tem um erro, não mexi nela")?
    };
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("a configuração atual tem um erro, não mexi nela")?;
    match command {
        Some(command) => {
            servers.insert(ENTRY.into(), serde_json::json!({ "command": command }));
        }
        None => {
            servers.shift_remove(ENTRY);
        }
    }
    Ok(serde_json::to_string_pretty(&root)? + "\n")
}

fn edit_toml(text: &str, command: Option<&str>) -> Result<String> {
    let mut document: DocumentMut = text
        .parse()
        .context("a configuração atual tem um erro, não mexi nela")?;
    let servers = document
        .entry("mcp_servers")
        .or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true);
            Item::Table(table)
        })
        .as_table_like_mut()
        .context("a configuração atual tem um erro, não mexi nela")?;
    match command {
        Some(command) => {
            let mut entry = Table::new();
            entry.insert("command", value(command));
            servers.insert(ENTRY, Item::Table(entry));
        }
        None => {
            servers.remove(ENTRY);
        }
    }
    let new = document.to_string();
    // O arquivo continua com o mesmo tipo de quebra de linha.
    Ok(if text.contains("\r\n") {
        new.replace("\r\n", "\n").replace('\n', "\r\n")
    } else {
        new
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Um PC de mentira numa pasta temporária.
    pub fn places(name: &str) -> Places {
        let root = std::env::temp_dir().join(format!("coolhead-ia-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        Places {
            roaming: root.join("roaming"),
            local: root.join("local"),
            claude_code: root.clone(),
            codex: root.join(".codex"),
            programs: Vec::new(),
            copies: root.join("copias"),
            home: root,
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const EXE: &str = r"C:\Coolhead\coolhead-mcp.exe";

    #[test]
    fn only_installed_ais_are_listed() {
        let places = places("lista");
        let all = [
            AiKind::Claude,
            AiKind::ClaudeCode,
            AiKind::Codex,
            AiKind::Openbot,
        ];
        assert!(all.iter().all(|kind| places.find(*kind).is_none()));
        write(&places.home.join(".local/bin/claude.exe"), "");
        write(&places.roaming.join("npm/codex.cmd"), "");
        assert_eq!(places.find(all[1]), Some(("Claude Code", false)));
        assert_eq!(places.find(all[2]), Some(("Codex", false)));
        std::fs::create_dir_all(places.local.join("Packages").join(CHATGPT_PACKAGE)).unwrap();
        assert_eq!(places.find(all[2]), Some(("ChatGPT e Codex", true)));
    }

    #[test]
    fn claude_config_keeps_everything_else() {
        let places = places("claude");
        let old = "\u{feff}{\n  \"z\": 1,\n  \"mcpServers\": {\n    \"outro\": {\n      \"command\": \"x\"\n    }\n  },\n  \"a\": [\n    true\n  ]\n}\n";
        let path = places.roaming.join("Claude/claude_desktop_config.json");
        write(&path, old);
        let exe = Path::new(EXE);
        assert!(!places.is_configured(AiKind::Claude, exe));
        places.connect(AiKind::Claude, exe).unwrap();
        assert!(places.is_configured(AiKind::Claude, exe));
        let copy = std::fs::read_dir(&places.copies)
            .unwrap()
            .next()
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read_to_string(copy.path()).unwrap(), old);
        places.disconnect(AiKind::Claude).unwrap();
        let now = std::fs::read_to_string(&path).unwrap();
        assert_eq!(now, old.trim_start_matches('\u{feff}'));
    }

    #[test]
    fn claude_from_the_store_uses_its_own_folder() {
        let places = places("loja");
        let folder = places.local.join("Claude-Data/claude_pzs8sxrjxfjjc");
        std::fs::create_dir_all(&folder).unwrap();
        places.connect(AiKind::Claude, Path::new(EXE)).unwrap();
        assert!(folder.join("claude_desktop_config.json").is_file());
        assert!(!places.roaming.exists());
    }

    #[test]
    fn broken_config_is_not_touched() {
        let places = places("quebrada");
        for (kind, path) in [
            (
                AiKind::Claude,
                places.roaming.join("Claude/claude_desktop_config.json"),
            ),
            (AiKind::Codex, places.codex.join("config.toml")),
        ] {
            for text in ["{ quebrado = ", "[]x"] {
                write(&path, text);
                assert!(places.connect(kind, Path::new(EXE)).is_err());
                assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
            }
        }
        // Existe, mas é de outro tipo.
        assert!(edit_json(r#"{"mcpServers": 1}"#, Some(EXE)).is_err());
        assert!(edit_toml("mcp_servers = 1", Some(EXE)).is_err());
    }

    #[test]
    fn codex_config_keeps_comments_and_line_ends() {
        let places = places("codex");
        let path = places.codex.join("config.toml");
        for end in ["\n", "\r\n"] {
            let old =
                "# meu\nmodel = \"x\" # nota\n\n[mcp_servers.outro]\ncommand = 'y'\n\n[z]\na = 1\n"
                    .replace('\n', end);
            write(&path, &old);
            places.connect(AiKind::Codex, Path::new(EXE)).unwrap();
            let new = std::fs::read_to_string(&path).unwrap();
            assert!(new.contains("[mcp_servers.coolhead]"), "{new}");
            assert_eq!(new.matches('\n').count(), new.matches(end).count());
            places.disconnect(AiKind::Codex).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), old);
        }
        std::fs::remove_file(&path).unwrap();
        places.connect(AiKind::Codex, Path::new(EXE)).unwrap();
        assert!(places.is_configured(AiKind::Codex, Path::new(EXE)));
    }

    #[test]
    fn old_copies_are_removed() {
        let places = places("copias");
        let path = places.codex.join("config.toml");
        write(&path, "");
        for _ in 0..COPIES + 3 {
            places.copy(AiKind::Codex).unwrap();
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(std::fs::read_dir(&places.copies).unwrap().count(), COPIES);
    }
}

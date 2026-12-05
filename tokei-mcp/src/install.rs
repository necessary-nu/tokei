use std::io::{BufRead, Write};
use std::process::{Command, Stdio};

const BINARY_NAME: &str = env!("CARGO_PKG_NAME");

// [spec:tokei:req:mcp-install.codex]
const CODEX_MCP_ARGS: &[&str] = &["mcp", "add", BINARY_NAME, "--", BINARY_NAME];
// [spec:tokei:req:mcp-install.claude]
const CLAUDE_MCP_ARGS: &[&str] = &[
    "mcp",
    "add",
    "--transport",
    "stdio",
    BINARY_NAME,
    "--",
    BINARY_NAME,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum AiClient {
    Claude,
    Codex,
}

impl AiClient {
    fn name(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
        }
    }

    fn register_args(self) -> (&'static str, &'static [&'static str]) {
        match self {
            Self::Claude => ("claude", CLAUDE_MCP_ARGS),
            Self::Codex => ("codex", CODEX_MCP_ARGS),
        }
    }

    fn command_display(self) -> String {
        let (program, args) = self.register_args();
        let mut parts = vec![program];
        parts.extend_from_slice(args);
        parts.join(" ")
    }
}

// [spec:tokei:req:mcp-install]
fn selected_clients(claude: bool, codex: bool) -> Vec<AiClient> {
    if claude || codex {
        let mut clients = Vec::new();
        if claude {
            clients.push(AiClient::Claude);
        }
        if codex {
            clients.push(AiClient::Codex);
        }
        clients
    } else {
        vec![AiClient::Claude, AiClient::Codex]
    }
}

// [spec:tokei:req:mcp-install.codex]
fn command_in_path(program: &str) -> bool {
    match Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
    {
        Ok(_) => true,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
    }
}

// [spec:tokei:req:mcp-install.claude]
fn confirm_with(
    client_name: &str,
    command_text: &str,
    reader: &mut impl BufRead,
    writer: &mut impl Write,
) -> std::io::Result<bool> {
    write!(
        writer,
        "Detected {client_name} => run `{command_text}` [y/N] ? "
    )?;
    writer.flush()?;

    let mut input = String::new();
    reader.read_line(&mut input)?;
    let answer = input.trim().to_ascii_lowercase();
    Ok(matches!(answer.as_str(), "y" | "yes"))
}

// [spec:tokei:req:mcp-install.claude]
// [spec:tokei:req:mcp-install.codex]
fn run_register(program: &str, args: &[&str]) -> std::io::Result<bool> {
    let output = Command::new(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;

    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stdout = stdout.trim();
        if !stdout.is_empty() {
            println!("  {stdout}");
        }
        println!("  ok");
        return Ok(true);
    }

    let stderr = String::from_utf8_lossy(&output.stderr);
    let stderr = stderr.trim();
    if !stderr.is_empty() {
        eprintln!("  {stderr}");
    }
    eprintln!("  failed");
    Ok(false)
}

// [spec:tokei:req:mcp-install]
pub fn run(claude: bool, codex: bool) -> Result<(), std::io::Error> {
    let clients = selected_clients(claude, codex);
    let mut attempted = 0usize;
    let mut succeeded = 0usize;
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = std::io::stdout();

    for client in &clients {
        let (program, args) = client.register_args();

        if !command_in_path(program) {
            println!("  skip {}: not found in PATH", client.name());
            continue;
        }

        attempted += 1;
        let command_text = client.command_display();
        if !confirm_with(client.name(), &command_text, &mut reader, &mut stdout)? {
            println!("  skip {}: declined", client.name());
            continue;
        }

        println!("  running: {command_text}");
        if run_register(program, args)? {
            succeeded += 1;
        }
    }

    if succeeded > 0 {
        println!("registered {BINARY_NAME} with {succeeded} client(s)");
    } else if attempted == 0 {
        eprintln!("no supported AI client found in PATH (looked for: claude, codex)");
        std::process::exit(1);
    } else {
        eprintln!("no registration succeeded");
        std::process::exit(1);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    // [spec:tokei:req:mcp-install/test]
    // [spec:tokei:req:mcp-install.claude/test]
    // [spec:tokei:req:mcp-install.codex/test]
    #[test]
    fn selected_clients_order_and_command_display() {
        assert_eq!(
            selected_clients(false, false),
            vec![AiClient::Claude, AiClient::Codex]
        );
        assert_eq!(selected_clients(true, false), vec![AiClient::Claude]);
        assert_eq!(selected_clients(false, true), vec![AiClient::Codex]);
        assert_eq!(
            selected_clients(true, true),
            vec![AiClient::Claude, AiClient::Codex]
        );

        assert_eq!(
            AiClient::Claude.command_display(),
            "claude mcp add --transport stdio tokei-mcp -- tokei-mcp"
        );
        assert_eq!(
            AiClient::Codex.command_display(),
            "codex mcp add tokei-mcp -- tokei-mcp"
        );
    }

    // [spec:tokei:req:mcp-install.claude/test]
    #[test]
    fn confirm_with_accepts_only_yes_variants() {
        for (input, expected) in [
            ("y\n", true),
            ("YES\n", true),
            ("  Yes \n", true),
            ("\n", false),
            ("n\n", false),
            ("no\n", false),
            ("yeah\n", false),
        ] {
            let mut reader = Cursor::new(input.as_bytes());
            let mut writer = Vec::new();
            let accepted = confirm_with("claude", "claude mcp add", &mut reader, &mut writer)
                .expect("confirm_with");
            assert_eq!(accepted, expected, "input={input:?}");
            assert_eq!(
                String::from_utf8(writer).unwrap(),
                "Detected claude => run `claude mcp add` [y/N] ? "
            );
        }
    }
}

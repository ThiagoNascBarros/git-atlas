//! What Git tells about long operations, from its `--progress` lines.

/// A step of an operation with the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub stage: &'static str,
    /// `None` while Git does not know how much there is.
    pub percent: Option<u8>,
    /// How much came and how fast, when Git tells.
    pub detail: String,
}

/// How Git LFS ends the names of its stages.
const LARGE: &str = "LFS objects";

/// Git's stages in English, as it writes them with `LC_ALL=C`, and how they show.
const STAGES: [(&str, &str); 13] = [
    ("Enumerating objects", "Enumerando objetos"),
    ("Counting objects", "Contando objetos"),
    ("Compressing objects", "Comprimindo objetos"),
    ("Receiving objects", "Recebendo objetos"),
    ("Unpacking objects", "Desempacotando objetos"),
    ("Resolving deltas", "Resolvendo diferenças"),
    ("Writing objects", "Enviando objetos"),
    ("Updating files", "Gravando arquivos"),
    ("Checking out files", "Gravando arquivos"),
    ("Checking connectivity", "Conferindo os objetos"),
    ("Filtering content", "Baixando arquivos grandes"),
    ("Downloading LFS objects", "Baixando arquivos grandes"),
    ("Uploading LFS objects", "Enviando arquivos grandes"),
];

impl Progress {
    /// `None` for a line that is not about progress.
    pub(super) fn parse(line: &str) -> Option<Self> {
        let line = line.strip_prefix("remote: ").unwrap_or(line);
        let (name, rest) = line.split_once(':')?;
        let (_, stage) = STAGES.iter().find(|(english, _)| *english == name)?;
        let rest = rest.trim();
        let (percent, rest) = match rest.split_once('%') {
            Some((percent, rest)) => (percent.parse().ok(), rest),
            None => (None, rest),
        };
        // ` (9/20), 1.20 MiB | 800.00 KiB/s, done.`: only the sizes say something new.
        if name.ends_with(LARGE) {
            return Some(Self { stage, percent, detail: large(rest).unwrap_or_default() });
        }
        let detail = rest.split(", ").find(|part| part.contains("iB") || part.contains(" bytes"));
        let detail = detail.unwrap_or_default().trim().replace('.', ",");
        Some(Self { stage, percent, detail })
    }
}

/// `(2/5), 126 MB | 3.1 MB/s`, from Git LFS: here the number of files says more than the speed.
fn large(rest: &str) -> Option<String> {
    let (files, rest) = rest.trim().strip_prefix('(')?.split_once(')')?;
    let (done, all) = files.split_once('/')?;
    let size = rest.trim_start_matches(", ").split(" | ").next()?.trim().replace('.', ",");
    Some(match size.as_str() {
        "" | "0 B" => format!("{done} de {all}"),
        _ => format!("{done} de {all}, {size}"),
    })
}

/// Cuts what Git writes into lines. A `\r` also ends one: Git writes over the same line.
#[derive(Debug, Default)]
pub(super) struct Lines {
    pending: Vec<u8>,
}

impl Lines {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let Some(end) = self.pending.iter().rposition(|byte| matches!(byte, b'\r' | b'\n')) else {
            return Vec::new();
        };
        let rest = self.pending.split_off(end + 1);
        let complete = std::mem::replace(&mut self.pending, rest);
        complete.split(|byte| matches!(byte, b'\r' | b'\n')).filter_map(clean).collect()
    }

    pub fn finish(self) -> Option<String> {
        clean(&self.pending)
    }
}

fn clean(line: &[u8]) -> Option<String> {
    // The server asks to erase the rest of the line, for terminals.
    let line = String::from_utf8_lossy(line).replace("\u{1b}[K", "");
    let line = line.trim_end();
    (!line.is_empty()).then(|| line.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> (&'static str, Option<u8>, String) {
        let progress = Progress::parse(line).unwrap();
        (progress.stage, progress.percent, progress.detail)
    }

    #[test]
    fn reads_the_lines_git_writes() {
        assert_eq!(
            parse("Receiving objects:  45% (9/20), 1.20 MiB | 800.00 KiB/s"),
            ("Recebendo objetos", Some(45), "1,20 MiB | 800,00 KiB/s".into())
        );
        assert_eq!(
            parse("Receiving objects: 100% (3/3), 212 bytes | 212.00 KiB/s, done."),
            ("Recebendo objetos", Some(100), "212 bytes | 212,00 KiB/s".into())
        );
        assert_eq!(
            parse("remote: Enumerating objects: 20, done."),
            ("Enumerando objetos", None, String::new())
        );
        assert_eq!(
            parse("remote: Counting objects:   5% (1/20)"),
            ("Contando objetos", Some(5), String::new())
        );
        assert_eq!(
            parse("Downloading LFS objects:  42% (2/5), 126.5 MB | 3.1 MB/s"),
            ("Baixando arquivos grandes", Some(42), "2 de 5, 126,5 MB".into())
        );
        assert_eq!(parse("Uploading LFS objects:   0% (0/1), 0 B | 0 B/s").2, "0 de 1");
        assert_eq!(parse("Resolving deltas: 100% (5/5), done.").1, Some(100));
        assert_eq!(Progress::parse("Cloning into 'loja'..."), None);
        assert_eq!(Progress::parse("fatal: Authentication failed for 'https://x'"), None);
    }

    #[test]
    fn lines_can_come_in_pieces() {
        let mut lines = Lines::default();
        assert!(lines.push(b"Receiving obj").is_empty());
        assert_eq!(
            lines.push(b"ects:  1% (1/99)\rReceiving objects:  2% (2/99)\rRe"),
            ["Receiving objects:  1% (1/99)", "Receiving objects:  2% (2/99)"]
        );
        assert_eq!(lines.push(b"mote: x        \x1b[K\n\nfim"), ["Remote: x"]);
        assert_eq!(lines.finish().as_deref(), Some("fim"));
    }
}

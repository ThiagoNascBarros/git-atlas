use std::{
    fs, io,
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

use super::{Account, AccountError, AccountStore, Authorizer, Place, Site, Vault, ssh_config};
use crate::{
    support::fs::write_atomic,
    vcs::git::{Askpass, Git, GitError, Network, Request, explain},
};

/// What `setsid` answers when there is no such program.
const NOT_FOUND: i32 = 127;
/// What `ssh` answers when it did not get in. Any other number came from the server.
const NOT_IN: i32 = 255;

/// The SSH of the user: their keys, their configuration and the programs that use them. Everything
/// here blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Computer {
    home: PathBuf,
    ssh: PathBuf,
    pub vault: Vault,
    authorizers: Vec<(Site, Authorizer)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// The private one.
    pub path: PathBuf,
    /// The line to give to the server.
    pub public: String,
}

fn file_error(path: &Path) -> impl FnOnce(io::Error) -> AccountError + use<> {
    let path = path.to_owned();
    move |error| AccountError::File(path, error)
}

fn public_of(key: &Path) -> PathBuf {
    let mut name = key.as_os_str().to_owned();
    name.push(".pub");
    name.into()
}

impl Computer {
    pub fn new(home: &Path) -> Self {
        let authorizer = |site| Some((site, Authorizer::of(site)?));
        Self {
            home: home.to_owned(),
            ssh: "ssh".into(),
            vault: Vault::new("secret-tool"),
            authorizers: Site::ALL.into_iter().filter_map(authorizer).collect(),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn with_programs(self, ssh: PathBuf, vault: PathBuf) -> Self {
        Self { ssh, vault: Vault::new(vault), ..self }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_authorizer(mut self, site: Site, authorizer: Authorizer) -> Self {
        self.authorizers = vec![(site, authorizer)];
        self
    }

    /// Who can send a key to the account of the user there. `None` when they have to paste it.
    pub fn authorizer(&self, place: &Place) -> Option<&Authorizer> {
        let (_, authorizer) = self.authorizers.iter().find(|it| Some(it.0) == place.site())?;
        Some(authorizer)
    }

    /// Made by GitAtlas.
    pub fn is_own(&self, key: &Path) -> bool {
        let name = key.file_name().unwrap_or_default().to_string_lossy();
        key.parent() == Some(&self.folder()) && name.starts_with("gitatlas_")
    }

    fn folder(&self) -> PathBuf {
        self.home.join(".ssh")
    }

    fn config(&self) -> PathBuf {
        self.folder().join("config")
    }

    /// As people write it, with `~`.
    pub fn short(&self, path: &Path) -> String {
        ssh_config::short(path, &self.home)
    }

    fn make_folder(&self) -> Result<(), AccountError> {
        let folder = self.folder();
        let made = fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder);
        made.map_err(file_error(&folder))
    }

    /// The keys the user has, with the one to suggest for this place first.
    pub fn keys(&self, place: &Place) -> Vec<PathBuf> {
        let files = fs::read_dir(self.folder()).into_iter().flatten().flatten();
        let mut keys: Vec<_> = files
            .filter_map(|file| {
                let path = file.path();
                let key = path.with_extension("");
                (path.extension()? == "pub" && key.is_file()).then_some(key)
            })
            .collect();
        let own = place.key_name();
        keys.sort_by_key(|key| {
            let name = key.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let order = match name.as_str() {
                _ if name.starts_with(&own) => 0,
                "id_ed25519" => 1,
                _ if name.starts_with("id_") => 2,
                // Of another account.
                _ if name.starts_with("gitatlas_") => 4,
                _ => 3,
            };
            (order, name)
        });
        keys
    }

    /// Where the next key of this place goes. It never takes the place of another.
    pub fn new_key(&self, place: &Place) -> PathBuf {
        let name = place.key_name();
        let first = self.folder().join(&name);
        let others = (2..).map(|number| self.folder().join(format!("{name}_{number}")));
        let is_free = |path: &PathBuf| !path.exists() && !public_of(path).exists();
        std::iter::once(first.clone()).chain(others).find(is_free).unwrap_or(first)
    }

    /// Creates the key of this place. With a password, `program` is GitAtlas's executable, which
    /// answers when `ssh-keygen` asks for it: in the command line, anyone could read it.
    pub fn create_key(
        &self,
        place: &Place,
        password: Option<(String, PathBuf)>,
        mut network: Network,
    ) -> Result<Key, AccountError> {
        self.make_folder()?;
        let path = self.new_key(place);
        let mut keygen = Command::new("ssh-keygen");
        let name = format!("gitatlas@{}", computer_name());
        keygen.args(["-q", "-t", "ed25519", "-C", &name, "-f"]).arg(&path);
        network.askpass = match password {
            Some((password, program)) => {
                let answer = move |request: Request| request.reply.send(&password);
                Some(Askpass::start(program, answer).map_err(GitError::Io)?)
            }
            None => {
                keygen.args(["-N", ""]);
                None
            }
        };
        let (status, said) = network.listen(&keygen, &[])?;
        match status.code() {
            Some(0) => self.key(&path),
            Some(NOT_FOUND) => Err(AccountError::SshMissing),
            _ => Err(GitError::Failed(said.join("\n")).into()),
        }
    }

    /// A key that exists.
    pub fn key(&self, path: &Path) -> Result<Key, AccountError> {
        let public = match fs::read_to_string(public_of(path)) {
            Ok(public) => public.trim().to_owned(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(AccountError::NoPublicKey(path.to_owned()));
            }
            Err(error) => return Err(AccountError::File(public_of(path), error)),
        };
        // The wrong file must not end in a page.
        if public.lines().count() != 1 || public.contains("PRIVATE KEY") {
            return Err(AccountError::NoPublicKey(path.to_owned()));
        }
        Ok(Key { path: path.to_owned(), public })
    }

    /// What [`Self::configure`] writes in `~/.ssh/config`.
    pub fn preview(&self, place: &Place, key: &Path) -> Vec<String> {
        ssh_config::lines(place, key, &self.home)
    }

    /// Makes SSH use this key there. Returns the copy of the file as it was, if it changed.
    pub fn configure(&self, place: &Place, key: &Path) -> Result<Option<PathBuf>, AccountError> {
        self.make_folder()?;
        let lines = self.preview(place, key);
        self.change_config(|text| ssh_config::with(text, place, &lines))
    }

    /// Takes out what [`Self::configure`] wrote.
    pub fn forget(&self, place: &Place) -> Result<Option<PathBuf>, AccountError> {
        self.change_config(|text| ssh_config::without(text, place))
    }

    /// The accounts, each with the key that SSH really uses there: the file may have changed.
    pub fn accounts(&self, store: &AccountStore) -> Result<Vec<Account>, AccountError> {
        let mut accounts = store.list().map_err(GitError::Io)?;
        let text = self.read_config()?.unwrap_or_default();
        for account in &mut accounts {
            if let Some(key) = ssh_config::key_in(&text, &account.place, &self.home) {
                account.key = key;
            }
        }
        Ok(accounts)
    }

    fn read_config(&self) -> Result<Option<String>, AccountError> {
        let file = self.config();
        match fs::read_to_string(&file) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(AccountError::File(file, error)),
        }
    }

    fn change_config(
        &self,
        change: impl FnOnce(&str) -> String,
    ) -> Result<Option<PathBuf>, AccountError> {
        let file = self.config();
        let old = self.read_config()?;
        let new = change(old.as_deref().unwrap_or_default());
        if new == old.as_deref().unwrap_or_default() {
            return Ok(None);
        }
        let private = |path: &Path| {
            fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
        };
        let copy = match &old {
            Some(old) => {
                let copy = self.copy_name();
                private(&copy)
                    .and_then(|mut file| io::Write::write_all(&mut file, old.as_bytes()))
                    .map_err(file_error(&copy))?;
                Some(copy)
            }
            None => {
                private(&file).map_err(file_error(&file))?;
                None
            }
        };
        write_atomic(&file, new.as_bytes()).map_err(file_error(&file))?;
        Ok(copy)
    }

    fn copy_name(&self) -> PathBuf {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let name = |number: u64| self.folder().join(format!("config.gitatlas-{number}"));
        (now..).map(name).find(|path| !path.exists()).unwrap_or_else(|| name(now))
    }

    /// Makes the addresses with `https://` of this place go through SSH, or stop going.
    pub fn swap_https(&self, git: &Git, place: &Place, swap: bool) -> Result<(), AccountError> {
        let Some(https) = place.https() else { return Ok(()) };
        let name = format!("url.{}.insteadOf", place.ssh());
        // Only this value: the user may have others for the same server.
        let same = format!("^{}$", https.replace('.', "\\."));
        let mut command = git.command(Path::new("/"));
        command.env("HOME", &self.home).args(["config", "--global"]);
        match swap {
            true => command.args(["--replace-all", &name, &https, &same]),
            false => command.args(["--unset-all", &name, &same]),
        };
        let output = command.output().map_err(GitError::Io)?;
        match output.status.code() {
            Some(0) => Ok(()),
            // There was nothing to take out.
            Some(5) if !swap => Ok(()),
            _ => {
                let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                Err(GitError::Failed(said).into())
            }
        }
    }

    /// Gets in the way Git would. Tells who the server says it is, if it says.
    pub fn test(&self, place: &Place, network: &Network) -> Result<Option<String>, AccountError> {
        self.enter(place, network, None)
    }

    /// The same as after [`Self::configure`], that is only for a key that gets in: nothing changes,
    /// so that whatever happens meanwhile SSH goes on with the key it has.
    pub fn try_key(
        &self,
        place: &Place,
        key: &Path,
        network: &Network,
    ) -> Result<Option<String>, AccountError> {
        let text = self.read_config()?.unwrap_or_default();
        let text = ssh_config::with(&text, place, &self.preview(place, key));
        // SSH leaves out the file of the system when it gets one.
        let text = format!("{text}\nMatch all\nInclude /etc/ssh/ssh_config\n");
        // Only the user can read it, and it goes away with this.
        let mut file = tempfile::NamedTempFile::new().map_err(GitError::Io)?;
        io::Write::write_all(&mut file, text.as_bytes()).map_err(GitError::Io)?;
        self.enter(place, network, Some(file.path()))
    }

    fn enter(
        &self,
        place: &Place,
        network: &Network,
        config: Option<&Path>,
    ) -> Result<Option<String>, AccountError> {
        let mut ssh = Command::new(&self.ssh);
        if let Some(config) = config {
            ssh.arg("-F").arg(config);
        }
        ssh.args(["-T", "-o", "ConnectTimeout=20"]).arg(format!("git@{}", place.host));
        let (status, said) = network.listen(&ssh, &[])?;
        match status.code() {
            Some(NOT_FOUND) => Err(AccountError::SshMissing),
            None | Some(NOT_IN) => Err(match explain(&said) {
                GitError::AccessDenied => AccountError::KeyRefused,
                error => error.into(),
            }),
            // These servers have no terminal to give, so they may end with an error.
            Some(_) => Ok(person_in(&said)),
        }
    }

    /// Deletes a key made by GitAtlas, and its password.
    pub fn delete_key(&self, key: &Path) -> Result<(), AccountError> {
        for file in [key.to_owned(), public_of(key)] {
            match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(AccountError::File(file, error));
                }
                _ => {}
            }
        }
        self.vault.forget(key);
        Ok(())
    }
}

/// Tells the keys of one computer from the ones of another in the list of the site.
pub(super) fn computer_name() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let name = name.trim();
    if name.is_empty() { "linux".to_owned() } else { name.to_owned() }
}

/// GitHub says `Hi ana! You've...`, GitLab `Welcome to GitLab, @ana!` and Bitbucket, sometimes,
/// `logged in as ana.`.
fn person_in(said: &[String]) -> Option<String> {
    said.iter().find_map(|line| {
        let after = |start: &str| line.split_once(start).map(|(_, rest)| rest);
        let name = match after("Hi ").or_else(|| after("Welcome to GitLab, @")) {
            Some(rest) => rest.split_once('!')?.0,
            None => after("logged in as ")?.trim_end_matches('.'),
        };
        (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| name.to_owned())
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use super::{
        super::testing::{computer, ssh},
        *,
    };

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn creates_a_key_for_each_site_without_taking_the_place_of_another() {
        let home = tempfile::tempdir().unwrap();
        let computer = computer(home.path());
        let place = Place::from(Site::GitHub);
        let create = || computer.create_key(&place, None, Network::silent()).unwrap();
        let first = create();
        assert_eq!(first.path, home.path().join(".ssh/gitatlas_github"));
        assert!(first.public.starts_with("ssh-ed25519 ") && first.public.contains(" gitatlas@"));
        assert_eq!((mode(&home.path().join(".ssh")), mode(&first.path)), (0o700, 0o600));
        assert_eq!(computer.short(&first.path), "~/.ssh/gitatlas_github");
        assert!(computer.is_own(&first.path) && !computer.is_own(&home.path().join(".ssh/id_rsa")));

        let second = create();
        assert_eq!(second.path, home.path().join(".ssh/gitatlas_github_2"));
        assert_eq!(computer.key(&first.path).unwrap(), first);

        computer.delete_key(&first.path).unwrap();
        assert!(!first.path.exists());
        assert!(matches!(computer.key(&first.path), Err(AccountError::NoPublicKey(_))));
        computer.delete_key(&first.path).unwrap();
    }

    #[test]
    fn suggests_the_key_that_fits_best() {
        let home = tempfile::tempdir().unwrap();
        let computer = computer(home.path());
        let place = Place::from(Site::GitLab);
        assert!(computer.keys(&place).is_empty());
        let folder = home.path().join(".ssh");
        fs::create_dir(&folder).unwrap();
        for name in ["gitatlas_github", "id_rsa", "gitatlas_gitlab", "trabalho", "id_ed25519"] {
            fs::write(folder.join(name), "").unwrap();
            fs::write(folder.join(format!("{name}.pub")), "ssh-ed25519 AAAA ana").unwrap();
        }
        fs::write(folder.join("so_publica.pub"), "").unwrap();
        fs::write(folder.join("known_hosts"), "").unwrap();
        let names: Vec<_> = computer.keys(&place);
        let names: Vec<_> = names.iter().map(|key| key.file_name().unwrap()).collect();
        let expected = ["gitatlas_gitlab", "id_ed25519", "id_rsa", "trabalho", "gitatlas_github"];
        assert_eq!(names, expected);

        // Someone swapped the files.
        fs::write(folder.join("trabalho.pub"), "-----BEGIN OPENSSH PRIVATE KEY-----").unwrap();
        let error = computer.key(&folder.join("trabalho")).unwrap_err();
        assert!(matches!(error, AccountError::NoPublicKey(_)));
    }

    #[test]
    fn the_configuration_of_the_user_is_kept_in_a_copy() {
        let home = tempfile::tempdir().unwrap();
        let computer = computer(home.path());
        let (place, key) = (Place::from(Site::Bitbucket), home.path().join(".ssh/x"));
        let config = home.path().join(".ssh/config");
        assert_eq!(computer.configure(&place, &key).unwrap(), None);
        assert_eq!(mode(&config), 0o600);
        // SSH understands it.
        let read =
            Command::new("ssh").arg("-G").arg("-F").arg(&config).arg("bitbucket.org").output();
        let understood = String::from_utf8(read.unwrap().stdout).unwrap();
        for line in ["user git", "hostname ssh.bitbucket.org", "identitiesonly yes"] {
            assert!(understood.lines().any(|it| it == line), "{line}");
        }
        assert_eq!(computer.forget(&place).unwrap().map(|it| mode(&it)), Some(0o600));
        assert_eq!(fs::read_to_string(&config).unwrap(), "");

        let mine = "Host loja\n  User ana\n";
        fs::write(&config, mine).unwrap();
        fs::set_permissions(&config, fs::Permissions::from_mode(0o644)).unwrap();
        let copy = computer.configure(&place, &key).unwrap().unwrap();
        assert_eq!((fs::read_to_string(&copy).unwrap().as_str(), mode(&copy)), (mine, 0o600));
        assert_eq!(mode(&config), 0o644);
        let text = fs::read_to_string(&config).unwrap();
        assert!(text.contains("IdentityFile ~/.ssh/x") && text.ends_with(mine));
        // Nothing to change, nothing to copy.
        assert_eq!(computer.configure(&place, &key).unwrap(), None);
        computer.forget(&place).unwrap();
        assert_eq!(fs::read_to_string(&config).unwrap(), mine);
        assert_eq!(computer.forget(&place).unwrap(), None);
    }

    #[test]
    fn a_key_is_tried_without_changing_the_configuration() {
        let home = tempfile::tempdir().unwrap();
        let computer = computer(home.path());
        let (place, folder) = (Place::from(Site::GitHub), home.path().join(".ssh"));
        let config = folder.join("config");
        computer.configure(&place, &folder.join("velha")).unwrap();
        let mine = fs::read_to_string(&config).unwrap() + "\nHost loja\n  User ana\n";
        fs::write(&config, &mine).unwrap();
        // It answers with what OpenSSH understands of the file it gets.
        ssh(home.path(), "echo Hi $(/usr/bin/ssh -G \"$@\" | sed -n 's/^identityfile .*\\///p')!");
        let answer = computer.try_key(&place, &folder.join("nova"), &Network::silent()).unwrap();
        assert_eq!(answer.as_deref(), Some("nova"));
        assert_eq!(fs::read_to_string(&config).unwrap(), mine);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        let refused = "echo 'Permission denied (publickey).' >&2; exit 255";
        ssh(home.path(), refused);
        let error = computer.try_key(&place, &folder.join("nova"), &Network::silent()).unwrap_err();
        assert!(matches!(error, AccountError::KeyRefused));
        assert_eq!(fs::read_to_string(&config).unwrap(), mine);
    }

    #[test]
    fn the_key_of_an_account_is_the_one_in_the_file() {
        let home = tempfile::tempdir().unwrap();
        let computer = computer(home.path());
        let store = AccountStore::new(home.path().join("accounts.json"));
        let key = |name: &str| home.path().join(".ssh").join(name);
        let place = Place::from(Site::GitHub);
        let account =
            Account { place: place.clone(), key: key("a"), person: None, swaps_https: false };
        store.put(account.clone()).unwrap();
        assert_eq!(computer.accounts(&store).unwrap(), [account]);
        computer.configure(&place, &key("b")).unwrap();
        assert_eq!(computer.accounts(&store).unwrap()[0].key, key("b"));
    }

    #[test]
    fn addresses_with_https_can_go_through_ssh() {
        let home = tempfile::tempdir().unwrap();
        let (computer, git) = (computer(home.path()), Git::default());
        let place = Place::from(Site::Bitbucket);
        let file = home.path().join(".gitconfig");
        let mine = "[url \"git@ssh.bitbucket.org:\"]\n\tinsteadOf = bb:\n";
        fs::write(&file, mine).unwrap();
        computer.swap_https(&git, &place, true).unwrap();
        computer.swap_https(&git, &place, true).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches("https://bitbucket.org/").count(), 1);
        assert!(text.contains("bb:"));
        computer.swap_https(&git, &place, false).unwrap();
        computer.swap_https(&git, &place, false).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), mine);
    }

    #[test]
    fn tells_who_the_server_says_it_is() {
        let test = |script: &str| {
            let home = tempfile::tempdir().unwrap();
            let computer = computer(home.path());
            ssh(home.path(), script);
            computer.test(&Site::GitHub.into(), &Network::silent())
        };
        let github = "for last; do :; done; [ \"$last\" = git@github.com ] || exit 255\n\
                      echo \"Hi ana! You've successfully authenticated, but\" >&2; exit 1";
        assert_eq!(test(github).unwrap().as_deref(), Some("ana"));
        let gitlab = "echo 'Welcome to GitLab, @bia!'";
        assert_eq!(test(gitlab).unwrap().as_deref(), Some("bia"));
        assert_eq!(test("echo 'authenticated via ssh key.'").unwrap(), None);
        let denied = "echo 'git@github.com: Permission denied (publickey).' >&2; exit 255";
        assert!(matches!(test(denied), Err(AccountError::KeyRefused)));
        let unknown = "echo 'Host key verification failed.' >&2; exit 255";
        assert!(matches!(test(unknown), Err(AccountError::Git(GitError::ServerUnknown))));
        let home = tempfile::tempdir().unwrap();
        let nowhere = Computer::new(home.path());
        let nowhere = nowhere.with_programs("/nada/ssh".into(), "/nada/x".into());
        let missing = nowhere.test(&Site::GitHub.into(), &Network::silent());
        assert!(matches!(missing, Err(AccountError::SshMissing)));
    }

    #[test]
    fn the_vault_keeps_the_password_of_a_key() {
        let home = tempfile::tempdir().unwrap();
        let vault = computer(home.path()).vault;
        let key = home.path().join(".ssh/x");
        assert_eq!(vault.find(&key), None);
        vault.keep(&key, "frase boa").unwrap();
        assert_eq!(vault.find(&key).as_deref(), Some("frase boa"));
        assert_eq!(vault.find(&home.path().join(".ssh/y")), None);
        vault.forget(&key);
        assert_eq!(vault.find(&key), None);
        let nowhere = Vault::new("/nada/secret-tool");
        assert!(vault.is_there() && !nowhere.is_there() && nowhere.keep(&key, "x").is_err());
    }
}

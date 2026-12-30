use std::{
    io,
    path::{Path, PathBuf},
};

use super::SigningProblem;

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("O Git não foi encontrado. Instale o pacote git para usar o GitAtlas.")]
    NotFound,
    #[error("A pasta {0} não existe mais.")]
    FolderGone(PathBuf),
    #[error("Não foi possível executar o Git: {0}")]
    Io(#[from] io::Error),
    #[error("O Git respondeu algo inesperado: {0}")]
    Unexpected(String),
    /// Git refuses to work in the folder of someone else, and GitAtlas does not go around it.
    #[error(
        "{0} pertence a outro usuário, e o Git não abre a pasta por segurança. Se você confia \
         nela, rode: git config --global --add safe.directory {0}"
    )]
    NotYours(PathBuf),
    /// The engine only writes with a Git it knows.
    #[error(
        "O Git {0} é antigo demais para alterar o repositório. Atualize para o 2.20 ou mais novo."
    )]
    TooOld(String),
    #[error(
        "Outro programa está usando este repositório. Espere ele terminar e tente de novo.\n{0}"
    )]
    Busy(String),
    #[error("Ainda há conflitos. Resolva e prepare estes arquivos antes do commit.")]
    ConflictsLeft,
    #[error("Não há nada preparado para o commit.")]
    NothingToCommit,
    #[error(
        "O Git não sabe quem você é. Rode: git config --global user.name \"Seu nome\" e \
         git config --global user.email \"seu@email\""
    )]
    IdentityMissing,
    #[error(
        "O repositório mudou fora do GitAtlas depois de \"{0}\". Para não perder nada, nada foi alterado."
    )]
    ChangedOutside(String),
    #[error("Não há alterações para guardar.")]
    NothingToStash,
    #[error("{0} tem alterações que seriam perdidas. Prepare um commit, guarde ou descarte antes.")]
    WouldOverwrite(PathBuf),
    #[error("Este stash não está mais na lista.")]
    StashGone,
    #[error("\"{0}\" não pode ser desfeito.")]
    CannotUndo(String),
    #[error("As cópias antigas já foram apagadas, então não dá para voltar.")]
    CopyGone,
    #[error("{0} não é um arquivo comum, então não há como guardar uma cópia dele.")]
    NotAFile(PathBuf),
    #[error("{0} mudou. Confira as diferenças outra vez.")]
    FileChanged(PathBuf),
    #[error("{0} não é um texto em UTF-8.")]
    NotText(PathBuf),
    #[error("{0} mudou enquanto você editava. Copie o que escreveu e abra outra vez.")]
    EditedElsewhere(PathBuf),
    /// Going to another commit would write over them.
    #[error("{} com alterações que seriam perdidas: {}", files_of(.0), names(.0))]
    ChangesInTheWay(Vec<PathBuf>),
    #[error("Já existe uma branch chamada \"{0}\".")]
    BranchExists(String),
    #[error("\"{0}\" não serve como nome de branch. Use letras, números, - _ . e / sem espaços.")]
    BadBranchName(String),
    #[error("Já existe uma tag chamada \"{0}\".")]
    TagExists(String),
    #[error("\"{0}\" não serve como nome de tag. Use letras, números, - _ . e / sem espaços.")]
    BadTagName(String),
    /// The tag and the server.
    #[error("A tag {0} não está no {1}.")]
    TagNotThere(String, String),
    #[error(
        "O repositório ainda não tem commits. Faça o primeiro antes de criar uma branch sem mudar \
         para ela."
    )]
    NoCommits,
    #[error("\"{0}\" é a branch atual. Mude para outra antes de excluir.")]
    BranchInUse(String),
    #[error(
        "Há uma operação pela metade neste repositório. Termine ou cancele antes de continuar."
    )]
    OperationLeft,
    /// Among the marks of a bisect.
    #[error(
        "O commit bom precisa vir antes do ruim. Se uma das marcas foi engano, desfaça e marque de \
         novo."
    )]
    GoodAfterBad,
    /// The configuration asks for a signature. `output` is what Git said.
    #[error("O commit não foi assinado. {problem}\n{output}")]
    NotSigned { problem: SigningProblem, output: String },
    #[error("Use um endereço https://, ssh://, usuario@servidor:pasta ou uma pasta.")]
    BadAddress,
    #[error("Já existe um remoto chamado \"{0}\".")]
    RemoteExists(String),
    #[error("\"{0}\" não serve como nome de remoto. Use letras, números, - _ e . sem espaços.")]
    BadRemoteName(String),
    #[error("Não foi possível criar a pasta {0}: {1}")]
    FolderNotMade(PathBuf, String),
    /// Every commit came. The folder stays.
    #[error(
        "O repositório foi clonado, mas faltou escrever arquivos. Corrija a causa e descarte as \
         alterações para tentar de novo.\n{0}"
    )]
    FilesMissing(String),
    #[error("Cancelado.")]
    Cancelled,
    #[error("O servidor ficou muito tempo sem responder. Confira a conexão e tente de novo.")]
    TimedOut,
    #[error("Não foi possível chegar ao servidor. Confira o endereço e a conexão.")]
    Unreachable,
    #[error("O servidor não aceitou o seu acesso. Confira a sua conta, a senha ou a chave SSH.")]
    AccessDenied,
    /// What was to be deleted there.
    #[error("O servidor já não tem o que era para excluir.")]
    AlreadyGone,
    #[error("O servidor não tem este repositório, ou a sua conta não pode vê-lo.")]
    RepositoryMissing,
    #[error("Este computador ainda não conhece o servidor, então o SSH não se conectou.")]
    ServerUnknown,
    #[error(
        "A identidade do servidor não é mais a de antes. Alguém pode estar no meio da conexão: \
         confirme com quem cuida do servidor antes de continuar."
    )]
    ServerChanged,
    #[error("Ainda não há o que enviar. Faça o primeiro commit antes.")]
    NothingToSend,
    #[error("Este repositório não tem nenhum remoto.")]
    NoRemote,
    #[error("\"{0}\" não acompanha nenhuma branch do servidor. Envie a branch para criar uma lá.")]
    NoUpstream(String),
    #[error(
        "\"{0}\" tem commits que o servidor não tem, e o servidor tem outros. Mude para ela e \
         puxe com merge ou rebase para juntar os dois lados."
    )]
    Diverged(String),
    #[error("\"{0}\" está aberta em outra pasta: {1}. Puxe por lá.")]
    BranchElsewhere(String, PathBuf),
    #[error("\"{0}\" está aberta em outra pasta: {1}. Uma branch só pode estar aberta em uma.")]
    BranchOpen(String, PathBuf),
    #[error("A pasta {0} já existe e não está vazia. Escolha outra.")]
    FolderTaken(PathBuf),
    #[error("Esta pasta não pode ser removida por aqui: é a aberta agora ou a principal.")]
    WorktreeStays,
    #[error("{0} não é mais uma worktree deste repositório.")]
    WorktreeGone(PathBuf),
    #[error("A worktree está travada{}. Destrave com git worktree unlock antes.", reason(.0))]
    WorktreeLocked(String),
    /// Going back would delete it.
    #[error(
        "Desfazer apagaria {0}, que tem arquivos ou commits só dela. Confira e remova essa pasta \
         pelo painel primeiro."
    )]
    FolderFirst(PathBuf),
    /// Since the user saw what would be lost.
    #[error("A pasta mudou enquanto você olhava. Confira de novo o que vai se perder.")]
    WorktreeChanged,
    #[error("\"{0}\" não serve. Escolha uma pasta dentro do projeto, como vendor/temas.")]
    OutsideTheProject(PathBuf),
    #[error(
        "Este repositório não tem a branch {0}. Confira o nome, ou deixe em branco para usar a \
         principal."
    )]
    SubmoduleBranchMissing(String),
    #[error(
        "Este repositório ainda não tem commits, então não há o que trazer. Faça o primeiro commit \
         nele e tente de novo."
    )]
    RepositoryEmpty,
    #[error("O Git ignora {0} neste projeto. Escolha outra pasta ou mude o .gitignore.")]
    PathIgnored(PathBuf),
    #[error("{0} não é mais um submódulo deste projeto.")]
    SubmoduleGone(PathBuf),
    #[error(
        "Um submódulo tem alterações que seriam perdidas. Abra o submódulo em uma aba, faça o \
         commit ou guarde as alterações, e tente de novo."
    )]
    SubmoduleChanged,
    #[error(
        "{0} tem commits que nenhuma branch tem. Abra o submódulo em uma aba e crie uma branch \
         antes de sair deles."
    )]
    SubmoduleLonely(PathBuf),
    #[error(
        "{0} é um submódulo, e descartar não muda o commit dele. No painel da esquerda, use \
         \"Atualizar para o commit do projeto\"."
    )]
    SubmoduleStays(PathBuf),
    #[error(
        "O Git LFS não está instalado neste computador, e este repositório precisa dele. Instale o \
         pacote git-lfs e tente de novo."
    )]
    LfsMissing,
    #[error("{0} já é rastreado pelo Git LFS.")]
    AlreadyTracked(String),
    #[error(
        "{0} não serve, porque o Git não aceita \"!\" no começo. Escreva só o que vai para o Git \
         LFS, como *.psd."
    )]
    PatternNegated(String),
    #[error(
        "O repositório já tem um hook {0} próprio, e o Git LFS precisa dele para enviar os \
         arquivos. Acrescente a esse hook a linha: git lfs {0} \"$@\""
    )]
    HookInTheWay(String),
    #[error(
        "O servidor não tem o conteúdo de algum arquivo grande. Peça a quem fez o commit para \
         enviar os arquivos grandes."
    )]
    ContentMissing,
    /// Nothing was changed.
    #[error(
        "Os seus commits batem com os do servidor em {} ({}). Nada mudou. Puxe com merge para \
         resolver.",
        files_of(.0), names(.0).trim_end_matches('.')
    )]
    RebaseConflicts(Vec<PathBuf>),
    /// It has commits that are not here.
    #[error("O servidor tem commits que você ainda não tem.")]
    PushRejected,
    #[error("Alguém enviou algo novo depois que você olhou. Nada foi enviado.")]
    LeaseBroken,
    /// By a rule of the server, with what it said.
    #[error("O servidor recusou o envio.\n{0}")]
    PushRefused(String),
    #[error("O hook {hook} terminou com o código {code}.\n{output}")]
    HookRefused { hook: String, code: i32, output: String },
    #[error("Há arquivos preparados. Faça o commit ou retire-os antes de continuar.")]
    StagedLeft,
    #[error("A branch atual já está como ficaria: não há nada para mudar.")]
    NothingToCopy,
    #[error("\"{0}\" já tem todos estes commits.")]
    NothingToMerge(String),
    #[error("\"{0}\" tem commits próprios, então não dá para só avançar. Crie um commit de merge.")]
    CannotForward(String),
    #[error(
        "As duas branches não têm nenhum commit em comum, então não dá para mesclar. Confira se \
         escolheu a branch certa."
    )]
    Unrelated,
    /// Nothing was changed.
    #[error(
        "Os dois lados mudaram as mesmas linhas em {} ({}). Nada mudou. Crie um commit de merge \
         para resolver.",
        files_of(.0), names(.0).trim_end_matches('.')
    )]
    MergeConflicts(Vec<PathBuf>),
    #[error("{0} não é uma feature, uma release nem um hotfix.")]
    NotFlow(String),
    #[error(
        "As branches e os prefixos do Git Flow precisam ser nomes válidos e diferentes entre si."
    )]
    BadFlow,
    #[error("A branch {0} não existe aqui nem no remoto.")]
    BranchMissing(String),
    /// A branch and the one that it follows.
    #[error("{0} e {1} têm commits diferentes. Puxe {0} antes de concluir.")]
    BranchesApart(String, String),
    #[error("{1} tem commits que ainda não estão em {0}. Puxe-os antes de concluir.")]
    BranchBehind(String, String),
    /// The branch that receives, the other one and the files.
    #[error(
        "{into} e {from} mudaram as mesmas linhas em {} ({}). Nada mudou. Mescle {into} em {from}, resolva \
         os conflitos e conclua depois.",
        files_of(files), names(files).trim_end_matches('.')
    )]
    FlowConflicts { into: String, from: String, files: Vec<PathBuf> },
    #[error("Não há mais uma operação parada neste repositório.")]
    NoOperation,
    #[error("Este commit ficou sem nenhuma alteração. Use \"Pular commit\" para deixá-lo de fora.")]
    EmptyStep,
    #[error("Há alterações que não estão preparadas. Prepare ou descarte antes de continuar.")]
    UnstagedLeft,
    #[error("O commit {0} não faz parte da branch atual. Mude para a branch dele antes.")]
    NotInBranch(String),
    #[error("Este é o primeiro commit do repositório, e não há um anterior de onde partir.")]
    FirstCommit,
    /// What was arranged is about commits that are not there any more.
    #[error("A branch mudou enquanto você escolhia. Abra outra vez para ver os commits de agora.")]
    BranchMoved,
    #[error("O commit mais antigo não tem outro abaixo dele para se juntar.")]
    NothingToJoin,
    #[error("Só dá para juntar commits seguidos, um logo depois do outro.")]
    NotTogether,
    #[error("Um commit de merge não pode ser dividido.")]
    MergeCommit,
    /// Dividing a commit left one of the two with nothing.
    #[error("Os dois commits precisam ter alguma alteração. Marque uma parte para o primeiro.")]
    EmptyPart,
    #[error("A mensagem do commit não pode ficar sem título.")]
    NoTitle,
    #[error("{0} não tem mais conflitos.")]
    NoConflict(PathBuf),
    #[error("{0} não tem linhas para juntar em outro programa. Escolha uma das versões.")]
    NotLines(PathBuf),
    #[error("{0} não é um arquivo que outro programa possa abrir.")]
    NotForTools(PathBuf),
    /// Where it would open, as in `no Meld`, and what it said.
    #[error("Não foi possível abrir {place}. {said}")]
    ToolFailed { place: String, said: String },
    /// The ones that failed among several.
    #[error("{}", each_server(.0))]
    Servers(Vec<(String, GitError)>),
    /// What Git said.
    #[error("{0}")]
    Failed(String),
}

/// Says only once a reason that is the same for several.
fn each_server(failures: &[(String, GitError)]) -> String {
    let mut reasons = Vec::<(String, Vec<&str>)>::new();
    for (name, error) in failures {
        let reason = error.to_string();
        match reasons.iter_mut().find(|(it, _)| *it == reason) {
            Some((_, names)) => names.push(name),
            None => reasons.push((reason, vec![name])),
        }
    }
    let lines = reasons.iter().map(|(reason, names)| match names.split_last() {
        Some((last, others)) if !others.is_empty() => {
            format!("{} e {last}: {reason}", others.join(", "))
        }
        _ => format!("{}: {reason}", names.concat()),
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn files_of(files: &[PathBuf]) -> String {
    match files.len() {
        1 => "1 arquivo".to_owned(),
        number => format!("{number} arquivos"),
    }
}

/// The first ones, as there may be thousands.
fn names(files: &[PathBuf]) -> String {
    let names: Vec<_> = files.iter().take(3).map(|file| file.display().to_string()).collect();
    names.join(", ") + if files.len() > 3 { "..." } else { "." }
}

fn reason(reason: &str) -> String {
    if reason.is_empty() { String::new() } else { format!(" ({reason})") }
}

impl GitError {
    pub(super) fn folder_not_made(folder: &Path, error: &io::Error) -> Self {
        let reason = match error.kind() {
            io::ErrorKind::NotADirectory | io::ErrorKind::AlreadyExists => {
                "há um arquivo no caminho.".to_owned()
            }
            io::ErrorKind::PermissionDenied => {
                "você não tem permissão para escrever ali.".to_owned()
            }
            io::ErrorKind::ReadOnlyFilesystem => "o disco só deixa ler.".to_owned(),
            io::ErrorKind::StorageFull => "não há espaço no disco.".to_owned(),
            _ => error.to_string(),
        };
        Self::FolderNotMade(folder.to_path_buf(), reason)
    }

    /// `failures` has the ones that did not work.
    pub(crate) fn of_servers(mut failures: Vec<(String, Self)>) -> Result<(), Self> {
        // The user stopped all of them.
        if let Some(at) = failures.iter().position(|(_, error)| matches!(error, Self::Cancelled)) {
            return Err(failures.swap_remove(at).1);
        }
        if failures.is_empty() { Ok(()) } else { Err(Self::Servers(failures)) }
    }

    /// Never changes, for the journal and for who asks for help.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "git-missing",
            Self::FolderGone(_) => "folder-gone",
            Self::Io(_) => "system-error",
            Self::Unexpected(_) => "unexpected-answer",
            Self::NotYours(_) => "not-yours",
            Self::TooOld(_) => "git-too-old",
            Self::Busy(_) => "repository-busy",
            Self::ConflictsLeft => "conflicts-left",
            Self::NothingToCommit => "nothing-to-commit",
            Self::IdentityMissing => "identity-missing",
            Self::ChangedOutside(_) => "changed-outside",
            Self::NothingToStash => "nothing-to-stash",
            Self::WouldOverwrite(_) => "would-overwrite",
            Self::StashGone => "stash-gone",
            Self::CannotUndo(_) => "cannot-undo",
            Self::CopyGone => "copy-gone",
            Self::NotAFile(_) => "not-a-file",
            Self::FileChanged(_) => "file-changed",
            Self::EditedElsewhere(_) => "edited-elsewhere",
            Self::NotText(_) => "not-text",
            Self::ChangesInTheWay(_) => "changes-in-the-way",
            Self::BranchExists(_) => "branch-exists",
            Self::BadBranchName(_) => "bad-branch-name",
            Self::TagExists(_) => "tag-exists",
            Self::BadTagName(_) => "bad-tag-name",
            Self::TagNotThere(..) => "tag-not-there",
            Self::NoCommits => "no-commits",
            Self::BranchInUse(_) => "branch-in-use",
            Self::OperationLeft => "operation-left",
            Self::GoodAfterBad => "good-after-bad",
            Self::NotSigned { .. } => "not-signed",
            Self::BadAddress => "bad-address",
            Self::RemoteExists(_) => "remote-exists",
            Self::BadRemoteName(_) => "bad-remote-name",
            Self::FolderNotMade(..) => "folder-not-made",
            Self::FilesMissing(_) => "files-missing",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed-out",
            Self::Unreachable => "unreachable",
            Self::AccessDenied => "access-denied",
            Self::AlreadyGone => "already-gone",
            Self::RepositoryMissing => "repository-missing",
            Self::ServerUnknown => "server-unknown",
            Self::ServerChanged => "server-changed",
            Self::NothingToSend => "nothing-to-send",
            Self::NoRemote => "no-remote",
            Self::NoUpstream(_) => "no-upstream",
            Self::Diverged(_) => "diverged",
            Self::BranchElsewhere(..) => "branch-elsewhere",
            Self::BranchOpen(..) => "branch-open",
            Self::FolderTaken(_) => "folder-taken",
            Self::WorktreeStays => "worktree-stays",
            Self::WorktreeGone(_) => "worktree-gone",
            Self::WorktreeLocked(_) => "worktree-locked",
            Self::FolderFirst(_) => "folder-first",
            Self::WorktreeChanged => "worktree-changed",
            Self::OutsideTheProject(_) => "outside-the-project",
            Self::SubmoduleBranchMissing(_) => "submodule-branch-missing",
            Self::RepositoryEmpty => "repository-empty",
            Self::PathIgnored(_) => "path-ignored",
            Self::SubmoduleGone(_) => "submodule-gone",
            Self::SubmoduleChanged => "submodule-changed",
            Self::SubmoduleLonely(_) => "submodule-lonely",
            Self::SubmoduleStays(_) => "submodule-stays",
            Self::PatternNegated(_) => "pattern-negated",
            Self::LfsMissing => "lfs-missing",
            Self::AlreadyTracked(_) => "already-tracked",
            Self::HookInTheWay(_) => "hook-in-the-way",
            Self::ContentMissing => "content-missing",
            Self::RebaseConflicts(_) => "rebase-conflicts",
            Self::PushRejected => "push-rejected",
            Self::LeaseBroken => "lease-broken",
            Self::PushRefused(_) => "push-refused",
            Self::HookRefused { .. } => "hook-refused",
            Self::StagedLeft => "staged-left",
            Self::NothingToCopy => "nothing-to-copy",
            Self::NothingToMerge(_) => "nothing-to-merge",
            Self::CannotForward(_) => "cannot-forward",
            Self::Unrelated => "unrelated",
            Self::MergeConflicts(_) => "merge-conflicts",
            Self::NotFlow(_) => "not-flow",
            Self::BadFlow => "bad-flow",
            Self::BranchMissing(_) => "branch-missing",
            Self::BranchesApart(..) => "branches-apart",
            Self::BranchBehind(..) => "branch-behind",
            Self::FlowConflicts { .. } => "flow-conflicts",
            Self::NoOperation => "no-operation",
            Self::EmptyStep => "empty-step",
            Self::UnstagedLeft => "unstaged-left",
            Self::NotInBranch(_) => "not-in-branch",
            Self::FirstCommit => "first-commit",
            Self::BranchMoved => "branch-moved",
            Self::NothingToJoin => "nothing-to-join",
            Self::NotTogether => "not-together",
            Self::MergeCommit => "merge-commit",
            Self::EmptyPart => "empty-part",
            Self::NoTitle => "no-title",
            Self::NoConflict(_) => "no-conflict",
            Self::NotLines(_) => "not-lines",
            Self::NotForTools(_) => "not-for-tools",
            Self::ToolFailed { .. } => "tool-failed",
            Self::Servers(failures) => match failures.first() {
                Some((_, error)) => error.code(),
                None => "git-failed",
            },
            Self::Failed(_) => "git-failed",
        }
    }
}

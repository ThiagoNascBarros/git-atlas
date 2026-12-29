use std::{io, path::PathBuf};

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
    #[error("Cancelado.")]
    Cancelled,
    #[error("O servidor ficou muito tempo sem responder. Confira a conexão e tente de novo.")]
    TimedOut,
    #[error("Não foi possível chegar ao servidor. Confira o endereço e a conexão.")]
    Unreachable,
    #[error("O servidor não aceitou o seu acesso. Confira a sua conta, a senha ou a chave SSH.")]
    AccessDenied,
    #[error("O servidor não tem este repositório, ou a sua conta não pode vê-lo.")]
    RepositoryMissing,
    #[error("Este computador ainda não conhece o servidor, então o SSH não se conectou.")]
    ServerUnknown,
    #[error(
        "A identidade do servidor não é mais a de antes. Alguém pode estar no meio da conexão: \
         confirme com quem cuida do servidor antes de continuar."
    )]
    ServerChanged,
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
    BranchMissing(String),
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
    #[error("Há arquivos preparados. Faça o commit ou retire-os antes de juntar os dois lados.")]
    StagedLeft,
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
    /// What Git said.
    #[error("{0}")]
    Failed(String),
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
            Self::BranchInUse(_) => "branch-in-use",
            Self::OperationLeft => "operation-left",
            Self::GoodAfterBad => "good-after-bad",
            Self::NotSigned { .. } => "not-signed",
            Self::Cancelled => "cancelled",
            Self::TimedOut => "timed-out",
            Self::Unreachable => "unreachable",
            Self::AccessDenied => "access-denied",
            Self::RepositoryMissing => "repository-missing",
            Self::ServerUnknown => "server-unknown",
            Self::ServerChanged => "server-changed",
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
            Self::BranchMissing(_) => "branch-missing",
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
            Self::StagedLeft => "staged-left",
            Self::RebaseConflicts(_) => "rebase-conflicts",
            Self::PushRejected => "push-rejected",
            Self::LeaseBroken => "lease-broken",
            Self::PushRefused(_) => "push-refused",
            Self::HookRefused { .. } => "hook-refused",
            Self::Failed(_) => "git-failed",
        }
    }
}

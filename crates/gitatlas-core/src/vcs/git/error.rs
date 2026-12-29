use std::{io, path::PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("O Git não foi encontrado. Instale o pacote git para usar o GitAtlas.")]
    NotFound,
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

impl GitError {
    /// Never changes, for the journal and for who asks for help.
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotFound => "git-missing",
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
            Self::Failed(_) => "git-failed",
        }
    }
}

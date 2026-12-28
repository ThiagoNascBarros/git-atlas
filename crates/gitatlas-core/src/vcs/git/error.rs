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
    /// What Git said.
    #[error("{0}")]
    Failed(String),
}

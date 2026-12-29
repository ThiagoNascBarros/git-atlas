use std::{io, path::PathBuf};

use crate::vcs::git::GitError;

#[derive(Debug, thiserror::Error)]
pub enum AccountError {
    #[error("O SSH não foi encontrado. Instale o pacote openssh-client para conectar uma conta.")]
    SshMissing,
    #[error("Não foi possível ler ou gravar {0}: {1}")]
    File(PathBuf, io::Error),
    #[error("{0} não tem uma chave pública ao lado, em um arquivo .pub.")]
    NoPublicKey(PathBuf),
    /// By the server.
    #[error(
        "O servidor ainda não aceita esta chave. Confira se ela foi salva na sua conta e teste de novo."
    )]
    KeyRefused,
    #[error("O código venceu antes de ser usado. Peça outro.")]
    CodeExpired,
    #[error("O acesso foi negado no navegador.")]
    Denied,
    /// Of a page of the site, with what it said.
    #[error("O site recusou o pedido: {0}")]
    Refused(String),
    #[error("Não foi possível chegar ao site. Confira a conexão e tente de novo.")]
    Unreachable,
    #[error(transparent)]
    Git(#[from] GitError),
}

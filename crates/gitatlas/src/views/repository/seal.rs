//! What is known of the signature of a commit, below its title.

use gitatlas_core::vcs::git::{Signature, SignatureKind, Verdict};
use gpui_kit::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Role,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _,
    component::{Icon, StyledExt as _, h_flex, v_flex},
    div,
};

use crate::{
    assets::AppIcon,
    theme::{colors, ui},
};

pub fn seal(signature: &Signature, cx: &App) -> impl IntoElement + use<> {
    let colors = colors(cx);
    let (name, icon, color) = match signature.verdict {
        Verdict::Good => ("Verificado", AppIcon::Checkmark, colors.success),
        Verdict::Unconfirmed => ("Chave não confirmada", AppIcon::ShieldQuestion, colors.warning),
        Verdict::Expired => ("Assinatura vencida", AppIcon::ShieldQuestion, colors.warning),
        Verdict::NoKey => ("Sem a chave", AppIcon::PersonKey, colors.warning),
        Verdict::Unchecked => ("Não conferida", AppIcon::ShieldQuestion, colors.warning),
        Verdict::Revoked => ("Chave cancelada", AppIcon::Error, colors.danger),
        Verdict::Bad => ("Assinatura inválida", AppIcon::Error, colors.danger),
    };
    v_flex()
        .gap(ui(6.))
        .child(
            h_flex().child(
                h_flex()
                    .id("seal")
                    .role(Role::Status)
                    .aria_label(format!("Assinatura: {name}"))
                    .flex_none()
                    .h(ui(24.))
                    .pl(ui(8.))
                    .pr(ui(10.))
                    .gap(ui(6.))
                    .rounded(ui(12.))
                    .border_1()
                    .border_color(color)
                    .text_color(color)
                    .text_size(ui(12.))
                    .font_semibold()
                    .child(Icon::new(icon).size(ui(16.)))
                    .child(name)
                    .test_support(),
            ),
        )
        .child(div().text_size(ui(12.)).text_color(colors.secondary).child(about(signature)))
}

/// What the seal means, for this signature.
fn about(signature: &Signature) -> String {
    let kind = match signature.kind {
        SignatureKind::OpenPgp => "GPG",
        SignatureKind::Ssh => "SSH",
        SignatureKind::X509 => "X.509",
    };
    let of = signature.signer.as_ref().map(|it| format!(" de {it}")).unwrap_or_default();
    let key = signature.key.as_ref().map(|it| format!(": {it}")).unwrap_or_default();
    let signed = format!("Assinado com a chave {kind}{of}{key}");
    match (signature.verdict, signature.kind) {
        (Verdict::Good, _) => signed,
        (Verdict::Unconfirmed, SignatureKind::Ssh) => {
            format!("{signed}. Falta dizer ao Git de quem ela é, em gpg.ssh.allowedSignersFile.")
        }
        (Verdict::Unconfirmed, _) => {
            format!("{signed}. Falta dizer ao gpg que você confia nela.")
        }
        (Verdict::Expired, _) => format!("{signed}. A data dela já passou."),
        (Verdict::Revoked, _) => {
            format!("{signed}. Quem é dono desta chave avisou que ela não vale mais.")
        }
        (Verdict::NoKey, _) => format!("A chave pública não está neste computador{key}"),
        (Verdict::Unchecked, SignatureKind::Ssh) => {
            "Conferir uma assinatura SSH pede o Git 2.34 e o OpenSSH 8.2 ou mais novos.".to_owned()
        }
        (Verdict::Unchecked, _) => {
            format!("O programa que confere assinaturas {kind} não respondeu.")
        }
        (Verdict::Bad, _) => "O commit foi alterado depois de assinado. Desconfie dele.".to_owned(),
    }
}

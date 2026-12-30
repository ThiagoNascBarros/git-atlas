<p align="center">
  <img src="docs/imagens/icone.png" alt="Ícone do GitAtlas: um gato preto abraçado a um globo azul" width="128">
</p>

<h1 align="center">GitAtlas</h1>

<p align="center">
  <strong>O cliente Git livre para Linux</strong><br>
  Os fluxos do GitKraken, sem conta e sem recurso pago. Escrito em Rust, com GPUI.
</p>

<p align="center">
  <a href="CONSTITUTION.md">Constituição</a> ·
  <a href="#versões">Versões</a> ·
  <a href="#compilar">Compilar</a> ·
  <a href="README.md">Read in English</a>
</p>

---

> **O GitAtlas está no começo** e ainda não serve para o dia a dia. Hoje ele mostra o histórico e faz commits, com
> preparo por linha, stash e desfazer. Branches e remotos vêm a seguir.

O GitAtlas vai mostrar a história do repositório num grafo, montar commits por linha, resolver
conflitos, rebasear e trabalhar com pull requests, com desfazer em tudo que é local. Ele usa o Git
instalado no sistema, com a sua configuração e os seus hooks.

É irmão da [Olaria](https://github.com/ThiagoNascBarros/olaria), a IDE de C# e .NET para Linux, e
divide com ela a stack, a organização e o processo.

## Versões

| Versão | O que entrega | Situação |
|---|---|---|
| 0.1 Base | Janela, abrir repositórios, abas, `.deb` | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.1.0) |
| 0.2 Histórico | Grafo, detalhes, diffs, busca | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.2.0) |
| 0.3 Alterações | Preparar, commit, stash, desfazer | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.3.0) |
| 0.4 Branches | Criar, mesclar, arrastar, tags, Git Flow | Planejada |
| 0.5 Remotos | Clonar, buscar, puxar, enviar | Planejada |
| 0.6 Conflitos e rebase | Editor de três vias, rebase interativo | Planejada |
| 0.7 Investigar | Blame, histórico de arquivo, worktrees | Planejada |
| 0.8 Integrações | GitHub, pull requests, GitLab | Planejada |
| 0.9 Ambiente | Opções, atalhos, acessibilidade, inglês | Planejada |
| 0.10 Qualidade | Desempenho, Flatpak, relatório de falhas | Planejada |
| 1.0 | Lançamento | Planejada |

## Compilar

Precisa de uma sessão Wayland com driver Vulkan, do Git 2.20 ou mais novo, do
[Rust](https://rustup.rs) e, no Ubuntu:

```bash
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev libfontconfig-dev
```

```bash
cargo run --release
```

A primeira compilação demora, porque inclui o framework da interface. O `rustup` baixa sozinho a
versão do Rust que o projeto usa.

## Desenvolvimento

| Pasta | Conteúdo |
|---|---|
| `crates/gitatlas-core` | Backend: tudo que o app sabe sobre Git. Não conhece a interface |
| `crates/gitatlas/src/views` | Telas: mostram os dados que recebem e emitem eventos |
| `crates/gitatlas/src/workspace` | Ligação: leva os eventos das telas ao backend |

```bash
cargo test --workspace
```

Os testes em `crates/gitatlas/tests` abrem a janela inteira sem precisar de tela. Para salvar uma
imagem de cada passo:

```bash
GITATLAS_SHOTS=/tmp/gitatlas cargo test -p gitatlas --test ui
```

As regras do projeto estão na [constituição](CONSTITUTION.md). Branches, versões e como enviar uma
mudança estão em [CONTRIBUTING.md](CONTRIBUTING.md).

## Origem

O GitAtlas é uma implementação independente, baseada em documentação pública e comportamento
observável. Não contém código nem recursos visuais do GitKraken e não tem ligação com a GitKraken.
GitKraken é marca de seus donos.

A interface usa o [GPUI Kit](https://github.com/longbridge/gpui-kit) (Apache-2.0), os ícones
[Fluent](https://github.com/microsoft/fluentui-system-icons) (MIT), os logos do
[Simple Icons](https://github.com/simple-icons/simple-icons) (CC0) e as fontes Inter e Cascadia Code
(OFL). As licenças ficam ao lado dos arquivos, em `crates/gitatlas/assets`. Os logos do GitHub, do
GitLab e do Bitbucket são marcas de seus donos e só identificam cada serviço.

## Licença

O GitAtlas é licenciado sob [MIT](LICENSE-MIT) ou [Apache-2.0](LICENSE-APACHE), à sua escolha. Salvo
aviso em contrário, toda contribuição enviada segue a mesma licença, sem termos adicionais. Para relatar um problema de segurança, veja [SECURITY.md](SECURITY.md).

<p align="center">
  <img src="docs/imagens/icone.png" alt="Ícone do GitAtlas: um gato preto abraçado a um globo azul" width="128">
</p>

<h1 align="center">GitAtlas</h1>

<p align="center">
  <strong>O cliente Git livre para Linux</strong><br>
  Os fluxos do GitKraken, sem conta e sem recurso pago. Escrito em Rust, com GPUI.
</p>

<p align="center">
  <a href="#instalar">Instalar</a> ·
  <a href="#versões">Versões</a> ·
  <a href="CONTRIBUTING.md">Contribuir</a> ·
  <a href="README.md">Read in English</a>
</p>

---

> **O GitAtlas está no começo** e ainda não serve para o dia a dia. Hoje ele mostra o histórico, faz commits com
> preparo por linha, stash e desfazer, trabalha com branches, merges, tags e Git Flow, clona, busca, puxa e
> envia, resolve conflitos, faz rebase e edita commits antigos, e mostra quem escreveu cada linha de um arquivo. GitHub
> e pull requests vêm a seguir.

O GitAtlas vai mostrar a história do repositório num grafo, montar commits por linha, resolver
conflitos, rebasear e trabalhar com pull requests, com desfazer em tudo que é local. Ele usa o Git
instalado no sistema, com a sua configuração e os seus hooks.

É irmão da [Olaria](https://github.com/ThiagoNascBarros/olaria), a IDE de C# e .NET para Linux, e
divide com ela a stack, a organização e o processo.

## Instalar

É só isto para usar o GitAtlas. Não precisa compilar nada nem criar conta.

Funciona no **Ubuntu 24.04 ou mais novo**, em computadores Intel ou AMD de 64 bits.

1. [**Baixe o GitAtlas 0.7.0**](https://github.com/ThiagoNascBarros/git-atlas/releases/download/v0.7.0/gitatlas_0.7.0_amd64.deb) (20 MB). O arquivo vai para a sua pasta
   Downloads.
2. Abra o terminal com <kbd>Ctrl</kbd> <kbd>Alt</kbd> <kbd>T</kbd>, cole esta linha e aperte <kbd>Enter</kbd>. Ele pede
   a senha do seu computador:

   ```bash
   sudo apt install ~/Downloads/gitatlas_0.7.0_amd64.deb
   ```

3. Abra o **GitAtlas** no menu de aplicativos e escolha uma pasta que tenha um repositório Git.

**Para atualizar**, faça o mesmo com o arquivo mais novo da [página de versões](https://github.com/ThiagoNascBarros/git-atlas/releases). Suas configurações continuam.
**Para remover**, rode `sudo apt remove gitatlas`.

<details>
<summary>Algo deu errado?</summary>

- **`Unsupported file` ou `Arquivo não suportado`**: o arquivo está em outra pasta. Troque `~/Downloads` pelo lugar
  onde ele está.
- **`Depends: libc6` ou `Depende: libc6`**: o seu Ubuntu é mais antigo que o 24.04.
- **Instala, mas não abre**: o GitAtlas precisa de uma sessão Wayland, que é a padrão do Ubuntu, e de um driver de vídeo
  com Vulkan. Na tela de login, clique na engrenagem e escolha "Ubuntu", não "Ubuntu em Xorg".
- **Outro problema**: [abra uma issue](https://github.com/ThiagoNascBarros/git-atlas/issues/new) e conte o que
  aconteceu.

</details>

## Versões

| Versão | O que entrega | Situação |
|---|---|---|
| 0.1 Base | Janela, abrir repositórios, abas, `.deb` | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.1.0) |
| 0.2 Histórico | Grafo, detalhes, diffs, busca | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.2.0) |
| 0.3 Alterações | Preparar, commit, stash, desfazer | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.3.0) |
| 0.4 Branches | Criar, mesclar, arrastar, tags, Git Flow | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.4.0) |
| 0.5 Remotos | Clonar, buscar, puxar, enviar | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.5.0) |
| 0.6 Conflitos e rebase | Editor de três vias, rebase interativo | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.6.0) |
| 0.7 Investigar | Blame, histórico de arquivo, worktrees | [Lançada](https://github.com/ThiagoNascBarros/git-atlas/releases/tag/v0.7.0) |
| 0.8 Integrações | GitHub, pull requests, GitLab | Planejada |
| 0.9 Ambiente | Opções, atalhos, acessibilidade, inglês | Planejada |
| 0.10 Qualidade | Desempenho, Flatpak, relatório de falhas | Planejada |
| 1.0 | Lançamento | Planejada |

## Contribuir

Quer mudar o GitAtlas ou compilar por conta própria? O [CONTRIBUTING.md](CONTRIBUTING.md), em inglês, traz as
ferramentas, a organização do código e como enviar uma mudança. As regras do projeto estão na
[constituição](CONSTITUTION.md).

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

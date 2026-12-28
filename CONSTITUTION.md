# Constituição do GitAtlas

Este documento define o que o GitAtlas é, o que ele não é e as regras que toda mudança respeita.
Quando outro documento discordar deste, vale este.

## Missão

O GitAtlas é um cliente Git para desktop, **livre e de código aberto**, que oferece os mesmos
fluxos do GitKraken sem conta, sem assinatura e sem recurso pago. Primeiro no Linux.

É para quem quer enxergar a história do repositório, fazer commits limpos, resolver conflitos e
colaborar sem decorar comandos, e sem abrir mão do Git que já usa no terminal.

## Objetivos

1. **Paridade de fluxos com o GitKraken até a 1.0.0.** Cada épico do quadro diz qual recurso ele cobre.
2. **Segurança para experimentar.** Toda ação local pode ser desfeita.
3. **Rapidez em repositórios reais.** 100 mil commits abrem sem travar.
4. **Coesão com a [Olaria](https://github.com/ThiagoNascBarros/olaria).** Mesma stack, mesma organização
   de código, mesmo processo e mesma base visual, para que soluções passem de um projeto ao outro.

## O que o GitAtlas não é

- Não é uma cópia: não usa código, imagens, ícones nem paleta do GitKraken.
- Não é uma IDE. Editar código é trabalho da Olaria e de outros editores.
- Não é um serviço: não tem servidor próprio, conta nem telemetria.
- Não substitui o Git: usa o Git instalado e respeita a configuração dele.

## Princípios

### I. Trabalho original

A referência é a documentação pública e o comportamento observável do GitKraken. Ninguém copia código,
assets ou valores extraídos do aplicativo.

### II. O Git manda

- Toda escrita passa pelo programa `git` do sistema, com os hooks e a configuração do usuário.
- Suporte a Git 2.20 ou mais novo. Abaixo disso, o repositório abre só para leitura.
- Nada é gravado em `.git` sem uma ação do usuário.
- O GitAtlas nunca usa `safe.directory=*`.

### III. Tudo que é local pode ser desfeito

- Operações locais passam por um motor único, com trava, diário e estado anterior.
- O que não pode ser desfeito, como enviar ao remoto, avisa antes.
- Forçar envio só com lease.
- Cada erro tem um código estável e um texto que diz o que fazer.

### IV. A interface nunca trava

- Nenhum acesso a disco, rede ou processo na thread da interface.
- Metas para 100 mil commits: primeira tela em até 1 segundo e até 250 MB (PSS) em repouso.
- Desempenho se mede. Uma mudança que piora as medidas não entra sem justificativa no PR.

### V. Privacidade por padrão

- Nenhum dado sai do computador sem uma ação ou autorização do usuário.
- Senhas e tokens ficam no credential helper do Git ou no chaveiro do sistema.
- Fotos de autores, consulta de versões e IA podem ser desligadas; fotos e IA começam desligadas.

### VI. Para todos

- Toda ação funciona pelo teclado, com foco visível.
- Contraste WCAG 2.2 AA nos dois temas. Cor nunca é o único sinal.
- A interface nasce em português, como a da Olaria. O inglês chega na versão 0.9 (Atlas-061).

### VII. Simples de manter

- O backend não conhece a interface.
- `unsafe` é proibido. `unwrap` e `expect` só em testes.
- Arquivos com cerca de 600 linhas no máximo, organizados por domínio.
- Todo épico chega com testes, inclusive de tela quando muda a tela.

## Stack

| Camada | Escolha |
|---|---|
| Linguagem | Rust, edição 2024 |
| Interface | GPUI, com [GPUI Kit](https://github.com/longbridge/gpui-kit), a mesma da Olaria |
| Git | O programa `git` do sistema |
| Fontes e ícones | Inter, Cascadia Code e Fluent System Icons |
| Licença | MIT ou Apache-2.0, à escolha de quem usa, a mesma da Olaria |

| Crate | Papel |
|---|---|
| `gitatlas-core` | Backend: tudo que o app sabe sobre Git. Não depende da interface |
| `gitatlas/src/views` | Telas: mostram dados e emitem eventos |
| `gitatlas/src/workspace` | Ligação: leva os eventos das telas ao backend |

Trocar uma linha destas tabelas exige emenda a este documento.

## Como trabalhamos

- O **[quadro](https://claude.ai/artifact/E1vyoJvFEHUeo9NqQ5uJii)** (acesso restrito) é a fonte do que fazer. Cada cartão é um épico `Atlas-<número>`, escrito como
  história de usuário, com critérios de aceite, prioridade e versão.
- **P0** é obrigatório na 1.0.0, **P1** é desejável e **P2** fica para depois.
- Um épico por vez para cada pessoa, um PR por épico, na branch `feature/Atlas-<número>`.
- O épico só vai para Concluída com os critérios atendidos, o CI verde e o PR mesclado.
- O **[design system](https://claude.ai/artifact/T31St76dD93bEFKfXSyEMX)** (acesso restrito) é a fonte das cores, medidas e componentes. O valor muda lá
  antes de mudar no código.
- O **[design do app](https://claude.ai/artifact/TRVfCaXnPPPPqt87g3TZpu)** (acesso restrito) é a referência de cada tela. Tela nova é desenhada e
  aprovada lá antes do código.
- Git Flow, Conventional Commits e versionamento semântico, como descrito em
  [CONTRIBUTING.md](CONTRIBUTING.md).

## Versões

| Versão | Entrega |
|---|---|
| 0.1 | Base: janela, abrir repositórios, abas, pacote `.deb` |
| 0.2 | Histórico: grafo, detalhes, diffs, busca |
| 0.3 | Alterações: preparar, commit, stash, desfazer e refazer |
| 0.4 | Branches: criar, mesclar, arrastar, cherry-pick, tags, Git Flow |
| 0.5 | Remotos: clonar, buscar, puxar, enviar, credenciais |
| 0.6 | Conflitos e rebase: editor de três vias, rebase interativo |
| 0.7 | Investigar: blame, histórico de arquivo, worktrees, submódulos |
| 0.8 | Integrações: GitHub, pull requests, GitLab, stash compartilhado |
| 0.9 | Ambiente: opções, paleta de comandos, acessibilidade, inglês |
| 0.10 | Qualidade: desempenho, Flatpak e outras distros, relatório de falhas |
| 1.0 | Lançamento |

Uma versão sai quando todos os seus P0 estão concluídos.

## Emendas

Uma emenda é um PR que muda este arquivo, explica o motivo e atualiza a versão abaixo: maior quando
remove ou inverte um princípio, menor quando acrescenta, correção quando só esclarece.

**Versão 1.0.1**, de 28 de dezembro de 2026. A 1.0.1 troca o prefixo dos épicos e das branches para `Atlas-<número>`.

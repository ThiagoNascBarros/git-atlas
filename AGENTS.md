# GitAtlas: instruções para agentes de IA

Cliente Git para desktop em Rust e GPUI. Leia a [constituição](CONSTITUTION.md) antes de mudar qualquer coisa
e siga o [CONTRIBUTING.md](CONTRIBUTING.md).

- **Um épico por PR**, na branch `feature/GITATLAS-<número>`, com base em `develop`.
- **Camadas:** `gitatlas-core` não depende da interface; `views` só mostra dados e emite eventos; `workspace` liga as duas.
- **Idiomas:** código, comentários e commits em inglês; textos da interface em português.
- **Bloqueios:** disco, rede e processos nunca na thread da interface; use `cx.background_spawn`.
- **Referência viva:** a Olaria (github.com/ThiagoNascBarros/olaria) resolve os mesmos problemas de GPUI e de Git. Veja lá antes de inventar.
- **GitKraken:** nunca copie código, assets nem valores extraídos do aplicativo.
- **Antes de entregar:** `cargo fmt --all`, `cargo clippy --workspace --all-targets --locked -- -D warnings` e `cargo test --workspace`. Se mudou a tela, veja a captura com `GITATLAS_SHOTS`.
- Nunca faça `push --force`, `reset --hard` nem apague branches sem pedido explícito.

Em máquina com pouca memória, rode uma tarefa pesada por vez, com `CARGO_BUILD_JOBS=2`.

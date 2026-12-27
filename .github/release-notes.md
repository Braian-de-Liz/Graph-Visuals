IDE leve em que o código vira um grafo 3D e os agentes de IA rodam ao lado, nos próprios CLIs.

## Novidades da 0.2.2

- **Suporte a Go no editor:** realce de sintaxe para `.go`, `go.mod` e `go.work`, sugestões de código básicas e indentação com tab, como no `gofmt`.
- **Navegação pelos imports de Go:** `Ctrl+clique` ou `F12` em um import abre o pacote dentro do projeto, localizado pelo `go.mod` (inclusive com vários módulos) ou em `vendor/`.
- **Ícone do Go** também em `go.mod`, `go.sum` e `go.work`.

## Novidades da 0.2.1

- **Pastas com símbolos coloridos** na árvore de arquivos: `src`, `components`, `docs`, `tests`, `.git`, `node_modules` e outras ganham um selo próprio no canto da pasta.
- **Desempenho:** o grafo redesenha menos, a árvore e o índice só são relidos quando arquivos surgem, somem ou mudam de nome, e operações pesadas saíram da thread da janela para ela não travar.

## Novidades da 0.2.0

- **Atualização automática:** a partir desta versão, as próximas chegam pela própria IDE. Um botão aparece na barra superior quando há versão nova, e nada é instalado sem você confirmar. Quem está na 0.1.0 precisa instalar esta versão à mão uma única vez.
- **Agentes personalizados:** os agentes que o Claude Code, Codex, Copilot, OpenCode, Kiro e Antigravity já encontram no projeto ou na sua pasta de usuário aparecem no painel do agente, prontos para iniciar direto.
- **Agentes no PC** (modo Agente central): mostra todos os CLIs de agente rodando no computador, com pasta, CPU e memória, e uma linha do tempo do que as sessões do Claude Code e do Codex estão fazendo. Essas ações também aparecem no grafo de execuções. Tudo é só leitura; nada é enviado aos agentes.
- **Modo ADE:** o antigo Agente central agora se chama ADE. Ele mostra em grafo o fluxo dos agentes ativos, com o terminal ao lado; o que já existia fica na aba Ferramentas.
- **Controle de versão no explorador:** preparar arquivos, fazer commit e push sem sair da IDE.
- **Monitor:** lê mais histórico por sessão, mostra as tarefas do Claude Code e, em caráter experimental, os passos do Kiro CLI e do Antigravity.
- **Ícones de linguagem** na árvore de arquivos.

> **Versão alpha.** Testada no Windows 10 e 11. macOS e Linux ainda não têm instalador.

## Qual arquivo baixar

| Arquivo | Para quem |
|---|---|
| `Graph.Visuals_x.y.z_x64-setup.exe` | A maioria das pessoas: instalador comum, não precisa de administrador |
| `Graph.Visuals_x.y.z_x64_en-US.msi` | Instalação gerenciada (empresa, GPO, Intune) |

## Antes de abrir

1. **Instale o Graphify**, que gera o grafo. Sem ele a IDE abre, mas o grafo fica vazio:
   ```bash
   uv tool install graphifyy
   # ou
   pipx install graphifyy
   ```
2. **Agentes são opcionais.** Claude Code, GitHub Copilot, Codex, OpenCode, Kiro CLI e Antigravity são detectados no PATH. Instale os que você já usa.

## Aviso do Windows (SmartScreen)

O instalador ainda não tem assinatura digital, então o Windows pode mostrar **"O Windows protegeu o computador"**. Para continuar: **Mais informações → Executar assim mesmo**. O código-fonte de tudo que vai no instalador está neste repositório, e o arquivo é gerado pelo GitHub Actions a partir dele.

## Problemas

Abra uma [issue](https://github.com/Braian-de-Liz/Graph-Visuals/issues) com a versão do Windows e o que aconteceu.

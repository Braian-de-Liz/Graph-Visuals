<div align="center">

<img src="design/brand/b1-cintilante.svg" width="112" alt="Graph Visuals" />

# Graph Visuals

**Uma IDE leve em que o código é um grafo 3D e os agentes de IA trabalham ao lado dele.**

Veja a estrutura do projeto como uma constelação, acompanhe em tempo real os arquivos que cada agente está alterando e use os CLIs originais (Claude Code, GitHub Copilot, Codex, OpenCode, Kiro) sem nenhuma intermediação.

![Tauri 2](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Rust](https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white)
![React 19](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)
![three.js](https://img.shields.io/badge/three.js-WebGL-000000?logo=threedotjs&logoColor=white)
![Status](https://img.shields.io/badge/status-alpha%20·%200.2.2-D5B66A)
![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-858B94)

<img src="docs/graph.png" alt="Grafo de um projeto com ~2.000 nós e 105 comunidades" width="860" />

</div>

> **English summary.** Graph Visuals is a lightweight desktop IDE (Tauri 2 + Rust + React) where your codebase is rendered as an interactive 3D knowledge graph built by [Graphify](https://pypi.org/project/graphifyy/). AI coding agents run as their *original* CLIs in real terminals, untouched: the IDE never injects prompts, arguments, environment variables or context. When an agent writes files, the matching nodes light up in the graph. UI is in Brazilian Portuguese; contributions in English are welcome.

---

## Sumário

- [Por que](#por-que)
- [Recursos](#recursos)
- [Princípios](#princípios)
- [Instalação](#instalação)
- [Uso](#uso)
- [Atalhos](#atalhos)
- [Arquitetura](#arquitetura)
- [Estrutura do repositório](#estrutura-do-repositório)
- [Contribuindo](#contribuindo)
- [Roadmap](#roadmap)
- [Créditos](#créditos)
- [Licença](#licença)

## Por que

Agentes de IA editam muitos arquivos rápido, e em uma árvore de diretórios é difícil perceber *onde* eles estão mexendo e *o que mais* depende disso. No Graph Visuals o grafo é a tela principal: cada arquivo, função e conceito é um nó, as comunidades aparecem como aglomerados, e a atividade dos agentes acende o grafo enquanto acontece.

## Recursos

**Grafo 3D do projeto**
- Gerado pelo Graphify e renderizado com three.js (WebGL, shaders próprios), pensado para milhares de nós.
- Layout orgânico por comunidades: nem esfera, nem disco; grupos bem separados. Vista padrão isométrica.
- Paleta própria com proporções definidas (dourado para identidade e hubs, vermelho para comunidades especiais, azul para estrutura).
- Atualização automática com o File Watcher (debounce de 4 s; com sessões em execução, no máximo uma análise a cada 30 s); as posições existentes são preservadas.
- **Atividade dos agentes:** arquivos gravados enquanto há uma sessão rodando no projeto brilham em dourado, e os vizinhos em vermelho, por 45 s.

**Agentes e terminais**
- Detecta no PATH: Claude Code, GitHub Copilot, Codex, OpenCode, Kiro CLI, PowerShell e Prompt de Comando. Também é possível adicionar qualquer CLI pelo caminho do executável.
- **Agentes do ambiente:** os agentes personalizados que o CLI já encontra no projeto ou na sua pasta de usuário aparecem no painel do agente, prontos para iniciar direto. A lista se atualiza quando esses arquivos mudam.
- **Agentes no PC** (modo Agente central): lista todos os CLIs de agente rodando no computador, abertos pela IDE ou em qualquer terminal, com pasta, CPU e memória. Também mostra uma linha do tempo do que cada sessão do Claude Code e do Codex está fazendo (comandos, edições, leituras, planos e falhas). Essas ações também aparecem como nós no grafo de execuções, ao lado das chamadas MCP. Tudo é só leitura dos processos e dos históricos que os próprios CLIs gravam; nada é enviado aos agentes.

  | CLI | Onde | Ao clicar |
  | --- | --- | --- |
  | Claude Code | `.claude/agents/`, `~/.claude/agents/` | `claude --agent <nome>` |
  | OpenCode | `.opencode/agents/` (até a raiz do repositório), `~/.config/opencode/agents/` e a chave `agents` do `opencode.json(c)` | `opencode --agent <nome>` |
  | Copilot CLI | `~/.copilot/agents/` (ou `$COPILOT_HOME/agents`), `.github/agents/` — `*.agent.md` ou `*.md` | `copilot --agent=<nome>` |
  | Kiro CLI | `.kiro/agents/`, `~/.kiro/agents/` — `*.json` ou `*.md` | `kiro-cli chat --agent <nome>` |
  | Antigravity | `.agents/agents/` (até a raiz do repositório), `~/.gemini/config/agents/` | `agy --agent <nome>` |
  | Codex | `.codex/agents/*.toml`, `~/.codex/agents/` | sessão normal + pedido pronto (veja abaixo) |

  Em caso de nomes repetidos, vale o do projeto, exceto no Copilot, em que o agente pessoal vence o do repositório (como no próprio CLI).

  O Codex não tem flag para iniciar já como um agente: os agentes dele só rodam como subagentes, chamados pelo agente principal. O mesmo vale para agentes do OpenCode com `mode: subagent`, do Antigravity com `mainAgent: false` e do Copilot com `user-invocable: false`. Agentes ocultos ou desativados (`hidden`, `disabled`) não aparecem. Para esses, a sessão abre sem argumentos e o pedido "Use o subagente <nome> para: " fica pronto no campo de entrada e na área de transferência. Você completa e envia; nada é enviado sozinho.
- Terminais reais (PTY + xterm.js) com copiar/colar no padrão do VS Code.
- Cinco posições para as sessões: painel inferior e dois andares em cada lateral. Escolha onde o agente abre ao iniciá-lo, ou **arraste a janelinha** até outra posição. Mover uma sessão nunca reinicia o processo.

**Edição e navegação**
- Formatador no editor (`Shift+Alt+F`, ou ao salvar, nas configurações): Go (`gofmt`), Rust (`rustfmt`), TypeScript/JavaScript (Prettier) e PHP (Pint ou PHP-CS-Fixer). Usa as ferramentas já instaladas na máquina ou no projeto; a IDE não embute nenhuma.
- Prévia de Markdown ao lado do código (`Ctrl+K V`) ou em tela cheia (`Ctrl+Shift+V`).
- Editor flutuante (CodeMirror 6) com realce para TS/JS, Rust, Go (incluindo `go.mod`), Python, JSON, CSS, HTML e Markdown; compacto, expandido ou maximizado, sempre ajustado ao espaço entre as laterais.
- **Salvamento automático** (configurável) com detecção de conflito: nunca sobrescreve uma alteração feita por um agente.
- `Ctrl+clique` / `F12` em um caminho de importação abre o arquivo importado. Em Go, o pacote é localizado pelo `go.mod` (ou em `vendor/`).
- `Ctrl+P` localiza arquivos, diretórios e símbolos no grafo, com os prefixos do VS Code (`>` comandos, `#` símbolos, `@` símbolos do arquivo, `:` linha).
- Explorador de arquivos (`Ctrl+L`) com menu de contexto: novo arquivo/pasta, renomear, excluir (para a Lixeira), copiar caminho, revelar no Explorador do Windows e abrir no terminal integrado.

**Leve de verdade**
- Sem Electron, sem servidor HTTP, sem banco de dados. Instalador de ~2–3 MB e executável de ~5 MB.
- **Atualização pela própria IDE:** quando sai uma versão nova, aparece um botão na barra superior. A instalação só acontece com a sua confirmação, e o pacote precisa da assinatura do projeto. Dá para desligar em Configurações.

## Princípios

1. **Isolamento dos agentes é inviolável.** O CLI é iniciado com o executável original, no diretório do projeto, sem argumentos, flags ou variáveis extras. A única exceção é escolher um agente do ambiente: nesse caso, por escolha explícita sua, o CLI recebe só a flag oficial de seleção (`claude --agent revisor`), mostrada antes de iniciar. Os arquivos dos agentes são apenas lidos. Só o que você digita é repassado ao processo. A IDE não lê, resume nem reaproveita conversas.
2. **O Graphify alimenta apenas a visualização.** O grafo nunca é injetado no contexto dos agentes. A saída fica no diretório de cache do app, fora do seu projeto.
3. **A atividade é observada, não interceptada.** O brilho no grafo vem do File Watcher (gravações em disco). Leituras feitas pelo agente não são visíveis, por design.
4. **Acesso a arquivos restrito ao projeto aberto.** Todo caminho recebido pelo backend é canonicalizado e validado contra a raiz do projeto.

## Instalação

> Testado no **Windows 10/11**. O código tem caminhos para macOS e Linux, mas eles ainda não foram testados.

### Pré-requisitos

| Ferramenta | Para quê | Instalação |
|---|---|---|
| [Node.js](https://nodejs.org/) 20+ | frontend e CLI do Tauri | instalador oficial |
| [Rust](https://rustup.rs/) estável | backend | `rustup` |
| WebView2 | runtime da janela (Windows) | já vem no Windows 11 |
| [Graphify](https://pypi.org/project/graphifyy/) | gerar o grafo | `uv tool install graphifyy` ou `pipx install graphifyy` |
| Agentes (opcional) | Claude Code, Copilot, Codex… | conforme cada fornecedor |

Os pré-requisitos do Tauri para cada sistema estão em [tauri.app/start/prerequisites](https://tauri.app/start/prerequisites/).

### Baixando o instalador (Windows)

Baixe na [última release](https://github.com/Braian-de-Liz/Graph-Visuals/releases/latest):

| Arquivo | Tamanho | Para quem |
|---|---|---|
| `Graph.Visuals_0.2.2_x64-setup.exe` | ~2,5 MB | A maioria das pessoas: instalador comum, não precisa de administrador |
| `Graph.Visuals_0.2.2_x64_en-US.msi` | ~3,3 MB | Instalação gerenciada (empresa, GPO, Intune) |

Antes de abrir, instale o [Graphify](https://pypi.org/project/graphifyy/) (`uv tool install graphifyy` ou `pipx install graphifyy`). Sem ele a IDE abre, mas o grafo fica vazio. Os agentes são opcionais e detectados no PATH.

O instalador ainda não é assinado. Se o Windows mostrar o aviso do SmartScreen, use **Mais informações → Executar assim mesmo**. Cada arquivo da release tem o SHA-256 listado na página, para você conferir o download.

### Rodando a partir do código

```bash
git clone https://github.com/Braian-de-Liz/Graph-Visuals.git
cd Graph-Visuals
npm install
npm run tauri dev
```

### Gerando o instalador

```bash
npm run tauri build
```

Os arquivos ficam em `src-tauri/target/release/bundle/` (`.msi` e `-setup.exe` no Windows).

### Publicando uma versão

O workflow `.github/workflows/release.yml` gera o instalador do Windows no GitHub Actions e abre uma release em rascunho.

1. Atualize a versão em `package.json`, `src-tauri/Cargo.toml` e `src-tauri/tauri.conf.json` (os três com o mesmo número).
2. Na aba **Actions**, abra **Release** e clique em **Run workflow**. A tag `v` + versão é criada junto com a release.
3. Quando o workflow terminar (uns 15 minutos), revise o rascunho em **Releases** e clique em **Publish release**.

As notas da release vêm de `.github/release-notes.md`.

Quem já tem a IDE instalada recebe a versão nova pela própria IDE: um botão aparece na barra superior e a instalação sempre pede confirmação. O instalador é assinado no workflow, o que exige uma configuração única de chaves. Veja [docs/autoupdate.md](docs/autoupdate.md).

## Uso

1. **Abra um projeto** (`Ctrl+O`). O último projeto aberto é reaberto automaticamente na próxima vez.
2. O grafo é carregado do cache e o Graphify roda em segundo plano para atualizá-lo.
3. **Inicie um agente** pela barra esquerda ou pelo painel inferior. Os ícones de posição ao lado de "Nova sessão" definem onde ele abre. Se o CLI tiver agentes personalizados no ambiente, eles aparecem em **Agentes do ambiente**: clique em um deles para abrir a sessão já como esse agente.
4. Trabalhe com o agente normalmente, digitando no próprio terminal. Os arquivos que ele gravar acendem no grafo.
5. Clique em um nó para inspecioná-lo e abra o arquivo no editor; use `Ctrl+P` para localizar qualquer coisa.

## Atalhos

Os atalhos seguem o VS Code. Os marcados com ★ funcionam mesmo com o foco em um terminal (não são enviados ao CLI). A lista completa fica em `Ctrl+K Ctrl+S`.

| Atalho | Ação |
|---|---|
| `Ctrl+P` ★ | Abrir rápido (arquivo, diretório, símbolo) |
| `Ctrl+Shift+P` / `F1` ★ | Paleta de comandos |
| `Ctrl+T` ★ | Ir para símbolo no projeto |
| `Ctrl+Shift+O` | Ir para símbolo no arquivo |
| `Ctrl+G` | Ir para a linha |
| `Ctrl+O` | Abrir pasta (projeto) |
| `Ctrl+N` ★ | Alternar a barra de ícones dos agentes |
| `Ctrl+B` ★ | Esconder / mostrar a lateral esquerda (painel e sessões), mantendo a barra de ícones |
| `Ctrl+I` ★ | Maximizar a sessão dentro do painel do agente / restaurar |
| `Ctrl+L` ★ | Alternar o explorador de arquivos |
| `Ctrl+J` ★ | Alternar o painel inferior |
| `` Ctrl+` `` / `Ctrl+'` ★ | Alternar o terminal |
| `` Ctrl+Shift+` `` ★ | Novo terminal |
| `Ctrl+K Z` | Modo zen (só o grafo) |
| `Ctrl+S` / `Ctrl+W` | Salvar / fechar o editor |
| `Shift+Alt+F` | Formatar o arquivo aberto |
| `F12` / `Ctrl+clique` | Abrir o arquivo de uma importação |
| `F2` / `Delete` | Renomear / excluir no explorador |
| `Ctrl+,` ★ | Configurações |
| `F11` ★ | Tela cheia |

## Arquitetura

```
┌──────────────────────────── Webview (React 19 + TypeScript) ────────────────────────────┐
│  GraphScene (three.js) ◄── layout.worker (Web Worker)     CodeMirror 6     xterm.js     │
│  stores mínimos (useSyncExternalStore): projeto · grafo · sessões · painéis · editor    │
└──────────────────────────────────────── IPC (invoke / eventos) ─────────────────────────┘
┌──────────────────────────────────── Desktop Core (Rust / Tauri 2) ──────────────────────┐
│  project   raiz do projeto e validação de caminhos                                      │
│  fs_ops    listar, ler, gravar (com detecção de conflito por mtime), indexar            │
│  fs_edit   criar, renomear, excluir (Lixeira), revelar no gerenciador de arquivos       │
│  watcher   File Watcher (notify) → evento fs://changed                                  │
│  graph     executa `graphify extract --code-only` e converte o graph.json               │
│  agents    detecta CLIs no PATH       pty   sessões PTY (portable-pty / ConPTY)         │
└─────────────────────────────────────────────────────────────────────────────────────────┘
```

- **Layout do grafo:** simulação de forças entre comunidades (Fruchterman–Reingold) com escala diferente por eixo, seguida de um relaxamento dos nós. Roda em um Web Worker para não travar a interface.
- **Renderização:** `THREE.Points` com shader próprio e uma camada aditiva separada só para o brilho de atividade.
- **Terminais:** cada sessão mantém um único `Terminal` do xterm.js vivo; o elemento é movido entre painéis, então trocar de posição não reinicia o processo.

## Estrutura do repositório

```
src/
  components/   interface (barra dos agentes, docks, editor, explorador, menus…)
  graph/        cena 3D, paleta, worker de layout
  state/        stores: projeto, grafo, sessões, editor, atividade, arrastar
  editor/       configuração do CodeMirror e links de importação
  lib/          IPC, atalhos, caminhos, busca difusa
  styles/       tokens e estilos
src-tauri/
  src/          backend em Rust (módulos descritos acima)
  icons/        ícones do app gerados a partir da marca
design/brand/   marca (SVGs) e o gerador gen-b.mjs
spec.md         especificação de produto e interface
```

## Contribuindo

Contribuições são bem-vindas: correções, suporte a outros agentes, testes em macOS/Linux, desempenho com grafos grandes.

1. Abra uma *issue* descrevendo o problema ou a ideia antes de mudanças grandes.
2. Faça um fork e crie um branch (`git checkout -b minha-melhoria`).
3. Antes de abrir o PR, verifique:
   ```bash
   npx tsc --noEmit
   npx vite build
   cd src-tauri && cargo build
   ```
4. Respeite os [princípios](#princípios), principalmente o isolamento dos agentes: nenhuma mudança deve alterar o processo, os argumentos, o ambiente ou a entrada dos CLIs.

A interface está em português do Brasil; textos novos devem seguir o mesmo idioma.

## Roadmap

- [ ] Busca no conteúdo dos arquivos (`Ctrl+Shift+F`)
- [ ] Recortar, copiar e colar arquivos no explorador
- [ ] Testes e builds para macOS e Linux
- [ ] Testes de desempenho com 5.000+ nós
- [ ] Abas no editor

## Créditos

- [Graphify](https://pypi.org/project/graphifyy/): extração do grafo de conhecimento.
- [Tauri](https://tauri.app/), [three.js](https://threejs.org/), [CodeMirror](https://codemirror.net/), [xterm.js](https://xtermjs.org/), [portable-pty](https://crates.io/crates/portable-pty).
- Ícones dos agentes: [Simple Icons](https://simpleicons.org/) (CC0) e o ícone oficial do [Kiro](https://kiro.dev/). As marcas pertencem aos respectivos donos e são usadas apenas para identificar cada ferramenta.

## Licença

Distribuído sob a [licença MIT](LICENSE): você pode usar, copiar, modificar e redistribuir o código, inclusive comercialmente, desde que mantenha o aviso de copyright e a licença.

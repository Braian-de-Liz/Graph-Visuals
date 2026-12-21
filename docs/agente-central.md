# Modo ADE (antes "Agente central")

Segunda interface da IDE, escolhida na barra superior (**Bancada** | **ADE**).
A Bancada continua exatamente como antes.

## Canvas

A tela principal, com visual inspirado no Maestri: um plano livre com terminais
de agentes e notas. Arraste o fundo para mover, Ctrl+roda para aproximar, clique
duplo no cabeçalho para centralizar em 100% (a seleção de texto no terminal só é
exata sem zoom), e use o minimapa para saltar. O ícone de alvo no cabeçalho puxa
um cabo entre dois blocos. Os cabos são só visuais: nada passa por eles, e os
agentes iniciam sem argumentos, como na Bancada. O quadro é salvo por projeto;
os processos não sobrevivem ao fechar a IDE.

Código: `src/state/canvas.ts`, `src/components/ade/AgentCanvas.tsx`.

## Fluxo

A aba Fluxo mostra um grafo de nós dos agentes ativos (processo aberto, ou
ação nos últimos 5 minutos): cada agente tem sua sequência de passos, ligada aos
arquivos que ele editou. Um arquivo tocado por mais de um agente vai para
"Arquivos em comum", destacado em dourado quando alguém o editou. Leituras
seguidas viram um nó só. À direita ficam os terminais dos agentes abertos pela
IDE (iniciados sem argumentos, como na Bancada); os abertos fora dela só podem
ser acompanhados. Os dados vêm do monitor descrito em "Agentes no PC", com os
mesmos limites: só Claude Code e Codex têm ações; os demais CLIs aparecem só
como processo, e ações internas de subagentes não são desenhadas. A ligação
entre processo, histórico e terminal é deduzida por agente, pasta e horário:
com dois agentes iguais na mesma pasta ela pode trocar.

Código: `src/lib/flow.ts`, `src/components/ade/*` e `src/styles/ade.css`.

## Ferramentas

A aba **Ferramentas** tem o antigo modo Agente central, sem mudanças: uma
camada de descoberta, gerenciamento e execução de ferramentas externas, inspirada
no CLI-Anything, e um agente central que as usa via MCP.

## Relação com o princípio de isolamento (spec.md)

Na Bancada, nada muda: os agentes iniciam sem argumentos, variáveis ou contexto
extra. No modo Agente central, **somente** a sessão iniciada como agente central
recebe, por escolha explícita do usuário, a configuração do servidor MCP
`graph-visuals` na linha de comando (`--mcp-config <arquivo>` no Claude Code,
`-c mcp_servers.graph-visuals…` no Codex). O comando completo fica visível no
rodapé do console. Para outros CLIs nada é passado: a configuração é mostrada
para registro manual. Nenhum arquivo de configuração dos agentes é alterado.

Ao iniciar o agente central, também é possível escolher um agente personalizado
do ambiente (ex.: um subagente em `.claude/agents`). A flag oficial do CLI
(`--agent <nome>`) entra antes da configuração MCP e aparece no comando do rodapé.

## Agentes no PC

Na área central, **Execuções | Agentes no PC** alterna entre o grafo de execuções e o monitor de agentes. O monitor mostra:

- **Em execução:** todo CLI de agente rodando no computador, aberto pela IDE (selo `IDE`) ou em qualquer terminal. Para cada um aparecem a pasta, há quanto tempo está aberto, CPU e memória. Os CLIs reconhecidos são Claude Code, Codex, GitHub Copilot, OpenCode, Kiro CLI e Antigravity. A fonte é a lista de processos do sistema, a mesma do Gerenciador de Tarefas.
- **Sessões recentes e linha do tempo:** pedidos, respostas, comandos, edições, leituras, buscas, planos, subagentes e falhas de cada sessão, lidos dos históricos que os próprios CLIs gravam:
  - Claude Code: `~/.claude/projects/*/*.jsonl` (ou `$CLAUDE_CONFIG_DIR`);
  - Codex: `~/.codex/sessions/AAAA/MM/DD/*.jsonl` (ou `$CODEX_HOME`).

  Arquivos de edição abrem no editor com um clique quando estão dentro do projeto. Copilot, OpenCode, Kiro e Antigravity aparecem, por enquanto, só como processos.
- **No grafo de execuções:** as ações observadas também viram nós, com contorno tracejado, ao lado das chamadas MCP. O agente e a sessão ficam à esquerda; a ação no centro, marcada como falha quando o histórico registra erro; e o tipo de ação à direita (Terminal, Edição de arquivos, Leitura, Busca, Web, Subagentes, Plano). O filtro **Observadas** mostra só elas, e clicar num nó abre os detalhes no Inspetor (comando, arquivos, erro). Chamadas ao próprio gateway `graph-visuals` não se repetem, porque já aparecem como execuções. Ações observadas não podem ser reexecutadas nem canceladas pela IDE.
- **Escopo:** "Este projeto", o padrão, mostra só o que roda dentro da pasta aberta; "Todos" mostra o computador inteiro.
- **Mostrar ações:** desligado, nenhum histórico é lido e só os processos aparecem.

Garantias (exceção documentada em `spec.md`):

- Somente leitura. Os históricos são abertos sem trava, só depois de gravados, e a IDE nunca escreve neles nem envia nada a um agente.
- Nada é guardado pela IDE: os eventos ficam só na memória, os últimos 2.000 entre todos os agentes.
- O grafo 3D continua alimentado só pelo diretório.
- O trabalho só acontece com o painel aberto: uma consulta a cada 2 s, que lê apenas o que foi acrescentado. Arquivos sem modificação há 12 h são ignorados.
- Os formatos dos históricos não são uma API oficial dos CLIs. Se mudarem, as ações daquele CLI deixam de aparecer até o leitor ser ajustado, mas os processos continuam.

Código: `src-tauri/src/agent_monitor.rs`, `src/state/monitor.ts` e `src/components/central/AgentMonitor.tsx`.

## Arquitetura

| Camada | Onde | Responsabilidade |
| --- | --- | --- |
| Interface | `src/components/central/*` | Catálogo, grafo de execuções, inspetor, artefatos, execução/fluxos, permissões |
| Estado / serviços | `src/state/tools.ts`, `src/lib/toolsIpc.ts` | Store e comandos Tauri |
| Agent Integration | `src-tauri/src/gateway.rs` | Gateway local + ponte MCP stdio |
| Tool Registry | `src-tauri/src/tools/registry.rs` | Fontes, descoberta, disponibilidade, versões |
| Contratos | `src-tauri/src/tools/mod.rs` | Manifesto, validação, montagem de argumentos, confinamento de caminhos |
| Permission Manager | `src-tauri/src/tools/permissions.rs` | Regras, pedidos de autorização, auditoria |
| Execution Engine | `src-tauri/src/execution.rs` | Processos, tempo limite, cancelamento, resultado padronizado, artefatos |
| Event Manager | `src-tauri/src/events.rs` | Eventos `tools://event` e histórico persistido |
| Orquestração | `src-tauri/src/orchestration.rs` | Fluxos com dependências, paralelismo, novas tentativas |

## Ferramentas

Fontes (um id repetido mantém a primeira):

1. Usuário: `<config da IDE>/tools/*.json` (registradas pela interface).
2. Projeto: `<projeto>/.graph-visuals/tools/*.json` — sempre pedem autorização a agentes.
3. CLI-Anything: executáveis `cli-anything-*` no PATH (operações `help` e `run --json …`).
4. Incluídas: Git, Graphify e ripgrep, somente leitura.

Manifesto:

```json
{
  "id": "exportador",
  "name": "Exportador",
  "command": "meu-cli",
  "versionArgs": ["--version"],
  "requires": [],
  "operations": [
    {
      "id": "exportar",
      "args": ["export", "{entrada}", "--out", "{saida}", {"when": "rapido", "args": ["--fast"]}],
      "params": [
        {"name": "entrada", "type": "path", "required": true},
        {"name": "saida", "type": "outputPath", "required": true},
        {"name": "rapido", "type": "boolean"}
      ],
      "sensitive": true,
      "jsonOutput": false,
      "timeoutMs": 60000
    }
  ]
}
```

Tipos de parâmetro: `string`, `number`, `boolean`, `path` (existente, no projeto),
`outputPath` (saída no projeto, vira artefato), `enum` (`options`), `stringList`.

## Segurança

- Executável chamado diretamente, sem shell; entrada padrão fechada; diretório de trabalho = raiz do projeto.
- Caminhos normalizados e confinados ao projeto (inclusive através de links simbólicos).
- Valores iniciados por `-` são recusados, salvo `allowFlags`.
- Tempo limite por operação (padrão 120 s), cancelamento com encerramento da árvore de processos, no máximo 4 processos simultâneos.
- Regras `allow` / `ask` / `deny` por ferramenta ou operação. Sem regra: leitura liberada; operações sensíveis e ferramentas do projeto pedem autorização quando o pedido vem de um agente. Pedidos sem resposta em 5 minutos são negados. Um interruptor desliga o acesso de agentes.
- Gateway só em `127.0.0.1`, porta aleatória, token aleatório gravado com permissão 0600; desligado por padrão.

## Agentes (MCP)

O agente central conversa com `graph-visuals mcp-bridge --gateway <arquivo> --agent <nome>`,
que repassa JSON-RPC ao gateway. Ferramentas expostas:

- `<ferramenta>__<operação>` para cada operação disponível;
- `gv_catalog` — catálogo completo, inclusive indisponíveis;
- `gv_run_plan` — fluxo com dependências; referências `${steps.ID.stdout}`, `${steps.ID.json.campo}`, `${steps.ID.artifacts.0}`;
- `gv_execution` — resultado completo de uma execução.

Toda chamada passa pelas permissões, aparece no grafo de execuções com o agente
como autor e fica no histórico.

## Validação

- `cargo test` cobre montagem de argumentos, confinamento, permissões, orquestração (dependências implícitas, ciclos, referências), artefatos e nomes MCP.
- Um teste de ponta a ponta (app real + ponte MCP) verificou: handshake, `tools/list`, chamadas reais de Git/ripgrep, artefato declarado, caminho fora do projeto, valor com `-`, regra `deny`, tempo limite, fluxo passando saída entre passos, ciclo rejeitado, token inválido e histórico persistido.
- Ainda não validado: o pedido de autorização interativo com um agente real, e a ponte MCP no Windows (o binário de release usa o subsistema de janela).

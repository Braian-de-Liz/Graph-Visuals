# Modo Agente central — Tool Execution System

Segunda interface da IDE, escolhida na barra superior (**Bancada** | **Agente central**).
A Bancada continua exatamente como antes. O modo Agente central acrescenta uma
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

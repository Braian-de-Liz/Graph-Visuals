// Estado do modo Agente central: catálogo de ferramentas, execuções, fluxos,
// permissões e o gateway que conecta o agente central às ferramentas.
import { createStore } from "../lib/store";
import {
  FINAL_STATES,
  gatewayLaunchSpec,
  gatewayStart,
  gatewayStatus,
  gatewayStop,
  onToolEvent,
  plansCancel,
  plansList,
  plansStart,
  toolsCancel,
  toolsClearHistory,
  toolsExecute,
  toolsHistory,
  toolsList,
  toolsPermissionRespond,
  toolsPermissions,
  toolsRefresh,
  toolsRegister,
  toolsSetAgentAccess,
  toolsSetRule,
  toolsUnregister,
  type ExecutionRecord,
  type GatewayStatus,
  type LaunchSpec,
  type PermissionRequest,
  type PermissionsInfo,
  type PlanRecord,
  type PlanSpec,
  type RegisteredTool,
  type Rule,
} from "../lib/toolsIpc";
import type { AgentInfo, AgentProfile } from "../lib/ipc";
import { delegateDraft, startSession } from "./sessions";
import { projectStore } from "./project";
import { toast } from "./ui";

export type CentralTab = "inspector" | "artifacts" | "run" | "permissions";

interface ToolsState {
  ready: boolean;
  tools: RegisteredTool[];
  refreshing: boolean;
  /** Mais recente primeiro. */
  executions: ExecutionRecord[];
  plans: PlanRecord[];
  permissions: PermissionsInfo;
  /** Pedidos de autorização aguardando resposta, na ordem de chegada. */
  pending: PermissionRequest[];
  gateway: GatewayStatus;
  selectedExecId: string | null;
  selectedToolId: string | null;
  tab: CentralTab;
  /** Operação pré-selecionada no formulário "Executar". */
  runTarget: { toolId: string; operation: string } | null;
  /** Sessão do agente central e a chave usada para reconhecê-la no gateway. */
  central: { sessionId: string; key: string; agentId: string; launch: LaunchSpec } | null;
}

export const toolsStore = createStore<ToolsState>({
  ready: false,
  tools: [],
  refreshing: false,
  executions: [],
  plans: [],
  permissions: { policy: { rules: {}, agentAccess: true }, pending: [], audit: [] },
  pending: [],
  gateway: { running: false, port: null, exe: "", gatewayFile: null, clients: [] },
  selectedExecId: null,
  selectedToolId: null,
  tab: "inspector",
  runTarget: null,
  central: null,
});

const err = (prefix: string) => (e: unknown) => toast(`${prefix}: ${e}`, "error");

// ---------- eventos do backend ----------

/** Trechos de saída chegam em rajadas: acumula e aplica uma vez por quadro. */
const outputBuffer = new Map<string, { stdout: string; stderr: string }>();
let flushScheduled = false;

function flushOutput() {
  flushScheduled = false;
  if (!outputBuffer.size) return;
  const chunks = new Map(outputBuffer);
  outputBuffer.clear();
  toolsStore.set((s) => ({
    executions: s.executions.map((x) => {
      const c = chunks.get(x.id);
      if (!c || FINAL_STATES.includes(x.state)) return x;
      return { ...x, stdout: (x.stdout + c.stdout).slice(-200_000), stderr: (x.stderr + c.stderr).slice(-200_000) };
    }),
  }));
}

function upsertExecution(rec: ExecutionRecord) {
  toolsStore.set((s) => {
    const i = s.executions.findIndex((x) => x.id === rec.id);
    if (i < 0) return { executions: [rec, ...s.executions].slice(0, 300) };
    const next = s.executions.slice();
    // Registros intermediários chegam sem a saída parcial já recebida.
    const prev = next[i];
    next[i] = FINAL_STATES.includes(rec.state) ? rec : { ...rec, stdout: prev.stdout || rec.stdout, stderr: prev.stderr || rec.stderr };
    return { executions: next };
  });
}

function upsertPlan(plan: PlanRecord) {
  toolsStore.set((s) => {
    const i = s.plans.findIndex((x) => x.id === plan.id);
    if (i < 0) return { plans: [plan, ...s.plans].slice(0, 50) };
    const next = s.plans.slice();
    next[i] = plan;
    return { plans: next };
  });
}

let started = false;

/** Carrega o estado inicial e passa a ouvir o backend (uma vez por janela). */
export async function initTools() {
  if (started) return;
  started = true;
  await onToolEvent((e) => {
    switch (e.kind) {
      case "execution":
        upsertExecution(e.record);
        break;
      case "output": {
        const b = outputBuffer.get(e.id) ?? { stdout: "", stderr: "" };
        b[e.stream] += e.data;
        outputBuffer.set(e.id, b);
        if (!flushScheduled) {
          flushScheduled = true;
          requestAnimationFrame(flushOutput);
        }
        break;
      }
      case "permission":
        toolsStore.set((s) => ({ pending: [...s.pending.filter((p) => p.executionId !== e.request.executionId), e.request] }));
        break;
      case "permissionResolved":
        toolsStore.set((s) => ({ pending: s.pending.filter((p) => p.executionId !== e.id) }));
        void loadPermissions();
        break;
      case "plan":
        upsertPlan(e.plan);
        break;
      case "registry":
        void toolsList().then((tools) => toolsStore.set({ tools }));
        break;
      case "gateway":
        void gatewayStatus().then((gateway) => toolsStore.set({ gateway }));
        break;
    }
  });
  const [tools, executions, plans, permissions, gateway] = await Promise.all([
    toolsList(),
    toolsHistory(),
    plansList(),
    toolsPermissions(),
    gatewayStatus(),
  ]).catch((e) => {
    toast(`Não foi possível carregar as ferramentas: ${e}`, "error");
    return [[], [], [], toolsStore.get().permissions, toolsStore.get().gateway] as const;
  });
  toolsStore.set({ ready: true, tools: [...tools], executions: [...executions], plans: [...plans], permissions, pending: permissions.pending, gateway });
  // O catálogo depende do projeto (manifestos em .graph-visuals/tools).
  let lastRoot = projectStore.get().root;
  projectStore.subscribe(() => {
    const root = projectStore.get().root;
    if (root !== lastRoot) {
      lastRoot = root;
      void refreshTools();
    }
  });
}

// ---------- registro ----------

export async function refreshTools() {
  toolsStore.set({ refreshing: true });
  try {
    toolsStore.set({ tools: await toolsRefresh() });
  } catch (e) {
    err("Falha ao atualizar o registro")(e);
  } finally {
    toolsStore.set({ refreshing: false });
  }
}

export async function registerTool(manifestText: string): Promise<boolean> {
  let manifest: unknown;
  try {
    manifest = JSON.parse(manifestText);
  } catch (e) {
    toast(`JSON inválido: ${(e as Error).message}`, "error");
    return false;
  }
  try {
    const id = await toolsRegister(manifest);
    toolsStore.set({ selectedToolId: id, tools: await toolsList() });
    toast(`Ferramenta registrada: ${id}`);
    return true;
  } catch (e) {
    err("Não foi possível registrar")(e);
    return false;
  }
}

export async function unregisterTool(id: string) {
  try {
    await toolsUnregister(id);
    toolsStore.set((s) => ({ selectedToolId: s.selectedToolId === id ? null : s.selectedToolId }));
    toast(`Ferramenta removida: ${id}`);
  } catch (e) {
    err("Não foi possível remover")(e);
  }
}

// ---------- execução ----------

export async function runOperation(toolId: string, operation: string, params: Record<string, unknown>) {
  try {
    const rec = await toolsExecute(toolId, operation, params);
    upsertExecution(rec);
    toolsStore.set({ selectedExecId: rec.id, tab: "inspector" });
    if (rec.state === "failed") toast(`${rec.toolName} · ${operation}: ${rec.error}`, "error");
  } catch (e) {
    err("Falha ao executar")(e);
  }
}

export const cancelExecution = (id: string) => void toolsCancel(id).catch(err("Falha ao cancelar"));

export async function clearHistory() {
  await toolsClearHistory().catch(err("Falha ao limpar"));
  toolsStore.set({ executions: await toolsHistory(), selectedExecId: null });
}

export async function startPlan(spec: PlanSpec): Promise<boolean> {
  try {
    const plan = await plansStart(spec);
    upsertPlan(plan);
    toast(`Fluxo iniciado: ${plan.name}`);
    return true;
  } catch (e) {
    err("Plano inválido")(e);
    return false;
  }
}

export const cancelPlan = (id: string) => void plansCancel(id).catch(err("Falha ao cancelar o fluxo"));

export const selectExecution = (id: string | null) => toolsStore.set({ selectedExecId: id, tab: "inspector" });

export const openRunForm = (toolId: string, operation: string) =>
  toolsStore.set({ runTarget: { toolId, operation }, tab: "run", selectedToolId: toolId });

// ---------- permissões ----------

export async function loadPermissions() {
  const permissions = await toolsPermissions().catch(() => null);
  if (permissions) toolsStore.set({ permissions });
}

export async function respondPermission(id: string, allow: boolean, remember: "once" | "operation" | "tool") {
  try {
    await toolsPermissionRespond(id, allow, remember);
  } catch (e) {
    err("Pedido expirado")(e);
  }
  toolsStore.set((s) => ({ pending: s.pending.filter((p) => p.executionId !== id) }));
  void loadPermissions();
}

export async function setRule(key: string, rule: Rule | null) {
  await toolsSetRule(key, rule).catch(err("Falha ao salvar a regra"));
  void loadPermissions();
}

export async function setAgentAccess(on: boolean) {
  await toolsSetAgentAccess(on).catch(err("Falha ao salvar"));
  void loadPermissions();
}

// ---------- gateway e agente central ----------

export async function toggleGateway(on: boolean) {
  try {
    toolsStore.set({ gateway: on ? await gatewayStart() : await gatewayStop() });
  } catch (e) {
    err("Gateway")(e);
  }
}

/**
 * Inicia o agente central conectado ao gateway. Para Claude Code e Codex a
 * configuração MCP vai na linha de comando desta sessão; para os demais o
 * agente inicia sem argumentos e a configuração é mostrada para registro manual.
 */
export async function launchCentralAgent(agent: AgentInfo, profile?: AgentProfile) {
  const root = projectStore.get().root;
  if (!root) {
    toast("Abra um projeto antes de iniciar o agente central.", "error");
    return;
  }
  try {
    if (!toolsStore.get().gateway.running) toolsStore.set({ gateway: await gatewayStart() });
    const key = `c${Date.now().toString(36)}`;
    const label = profile ? `${agent.name} · ${profile.name} (central)` : `${agent.name} (central)`;
    const spec = await gatewayLaunchSpec(agent.id, label, key);
    // Agente personalizado escolhido pelo usuário: a flag do CLI vem antes da
    // configuração MCP. Se ele só existir como subagente, não há flag: o
    // pedido de delegação fica pronto no campo de entrada.
    const launch = profile?.direct ? { ...spec, args: [...profile.args, ...spec.args] } : spec;
    const sessionId = startSession(agent, root, {
      args: launch.args,
      profile: profile?.name,
      draft: profile && !profile.direct ? delegateDraft(profile.name) : undefined,
      title: profile ? `${agent.name} · ${profile.name} — Agente central` : `${agent.name} — Agente central`,
    });
    toolsStore.set({ central: { sessionId, key, agentId: agent.id, launch } });
    if (!launch.automatic) toast(`${agent.name} não aceita MCP pela linha de comando: registre o servidor mostrado no painel.`);
  } catch (e) {
    err("Não foi possível iniciar o agente central")(e);
  }
}

export const forgetCentralAgent = () => toolsStore.set({ central: null });

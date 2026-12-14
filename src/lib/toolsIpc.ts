// Tool Execution System: tipos e comandos do backend (modo Agente central).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ToolSource = "builtin" | "cliAnything" | "user" | "project";
export type ParamKind = "string" | "number" | "boolean" | "path" | "outputPath" | "enum" | "stringList";

export interface ToolParam {
  name: string;
  type: ParamKind;
  required: boolean;
  description: string;
  options: string[];
  default?: unknown;
  allowFlags: boolean;
}

export type ArgTemplate = string | { when: string; args: string[] };

export interface ToolOperation {
  id: string;
  description: string;
  args: ArgTemplate[];
  params: ToolParam[];
  sensitive: boolean;
  timeoutMs: number | null;
  jsonOutput: boolean;
}

export interface ToolManifest {
  id: string;
  name: string;
  description: string;
  command: string;
  versionArgs: string[];
  requires: string[];
  tags: string[];
  operations: ToolOperation[];
  source: ToolSource;
}

export interface RegisteredTool {
  manifest: ToolManifest;
  available: boolean;
  path: string | null;
  version: string | null;
  missing: string[];
  manifestFile: string | null;
  error: string | null;
}

export interface Actor {
  kind: "user" | "agent";
  name: string;
  session?: string | null;
}

export type ExecState =
  | "queued"
  | "awaitingPermission"
  | "running"
  | "succeeded"
  | "failed"
  | "cancelled"
  | "timedOut"
  | "denied";

export const FINAL_STATES: ExecState[] = ["succeeded", "failed", "cancelled", "timedOut", "denied"];

export interface Artifact {
  path: string;
  rel: string;
  size: number;
  origin: "declared" | "reported";
}

export interface ExecutionRecord {
  id: string;
  toolId: string;
  toolName: string;
  operation: string;
  params: Record<string, unknown>;
  argv: string[];
  cwd: string | null;
  actor: Actor;
  planId: string | null;
  stepId: string | null;
  dependsOn: string[];
  state: ExecState;
  createdAt: number;
  startedAt: number | null;
  finishedAt: number | null;
  exitCode: number | null;
  stdout: string;
  stderr: string;
  truncated: boolean;
  json: unknown;
  artifacts: Artifact[];
  error: string | null;
}

export type StepState = "pending" | "running" | "succeeded" | "failed" | "skipped" | "cancelled";

export interface PlanRecord {
  id: string;
  name: string;
  actor: Actor;
  state: "running" | "succeeded" | "failed" | "cancelled";
  createdAt: number;
  finishedAt: number | null;
  steps: {
    id: string;
    tool: string;
    operation: string;
    dependsOn: string[];
    state: StepState;
    attempts: number;
    executionIds: string[];
    error: string | null;
  }[];
}

export interface PlanStepSpec {
  id: string;
  tool: string;
  operation: string;
  params?: Record<string, unknown>;
  dependsOn?: string[];
  retries?: number;
  continueOnError?: boolean;
}

export interface PlanSpec {
  name?: string;
  steps: PlanStepSpec[];
  maxParallel?: number;
}

export type Rule = "allow" | "ask" | "deny";

export interface PermissionRequest {
  executionId: string;
  toolId: string;
  toolName: string;
  operation: string;
  argv: string[];
  actor: Actor;
  sensitive: boolean;
  reason: string;
  at: number;
}

export interface AuditEntry {
  at: number;
  executionId: string;
  toolId: string;
  operation: string;
  actor: Actor;
  decision: "allowed" | "denied";
  by: "policy" | "user" | "default" | "timeout";
}

export interface PermissionsInfo {
  policy: { rules: Record<string, Rule>; agentAccess: boolean };
  pending: PermissionRequest[];
  audit: AuditEntry[];
}

export interface GatewayClient {
  id: number;
  agent: string;
  session: string | null;
  connectedAt: number;
  calls: number;
}

export interface GatewayStatus {
  running: boolean;
  port: number | null;
  exe: string;
  gatewayFile: string | null;
  clients: GatewayClient[];
}

export interface LaunchSpec {
  args: string[];
  mcpConfig: unknown;
  configFile: string | null;
  automatic: boolean;
}

export type ToolEvent =
  | { kind: "execution"; record: ExecutionRecord }
  | { kind: "output"; id: string; stream: "stdout" | "stderr"; data: string }
  | { kind: "permission"; request: PermissionRequest }
  | { kind: "permissionResolved"; id: string }
  | { kind: "plan"; plan: PlanRecord }
  | { kind: "registry" }
  | { kind: "gateway" };

export const toolsList = () => invoke<RegisteredTool[]>("tools_list");
export const toolsRefresh = () => invoke<RegisteredTool[]>("tools_refresh");
export const toolsRegister = (manifest: unknown) => invoke<string>("tools_register", { manifest });
export const toolsUnregister = (id: string) => invoke<void>("tools_unregister", { id });
export const toolsExecute = (toolId: string, operation: string, params: Record<string, unknown>) =>
  invoke<ExecutionRecord>("tools_execute", { request: { toolId, operation, params } });
export const toolsCancel = (id: string) => invoke<boolean>("tools_cancel", { id });
export const toolsHistory = () => invoke<ExecutionRecord[]>("tools_history");
export const toolsClearHistory = () => invoke<void>("tools_clear_history");
export const toolsPermissions = () => invoke<PermissionsInfo>("tools_permissions");
export const toolsSetRule = (key: string, rule: Rule | null) => invoke<void>("tools_set_rule", { key, rule });
export const toolsSetAgentAccess = (on: boolean) => invoke<void>("tools_set_agent_access", { on });
export const toolsPermissionRespond = (id: string, allow: boolean, remember: "once" | "operation" | "tool") =>
  invoke<void>("tools_permission_respond", { id, allow, remember });

export const plansStart = (plan: PlanSpec) => invoke<PlanRecord>("plans_start", { plan });
export const plansList = () => invoke<PlanRecord[]>("plans_list");
export const plansCancel = (id: string) => invoke<boolean>("plans_cancel", { id });

export const gatewayStatus = () => invoke<GatewayStatus>("gateway_status");
export const gatewayStart = () => invoke<GatewayStatus>("gateway_start");
export const gatewayStop = () => invoke<GatewayStatus>("gateway_stop");
export const gatewayLaunchSpec = (agentId: string, label: string, session: string) =>
  invoke<LaunchSpec>("gateway_launch_spec", { agentId, label, session });

export const onToolEvent = (cb: (e: ToolEvent) => void): Promise<UnlistenFn> =>
  listen<ToolEvent>("tools://event", (e) => cb(e.payload));

/** Nome que o agente vê no MCP (espelha `gateway::tool_name`). */
export const mcpName = (tool: string, op: string) =>
  `${tool.replace(/[^A-Za-z0-9_-]/g, "_")}__${op.replace(/[^A-Za-z0-9_-]/g, "_")}`.slice(0, 64);

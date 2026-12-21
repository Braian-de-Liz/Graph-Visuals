import { useLayoutEffect, useRef } from "react";
import { AgentGlyph } from "../Icons";
import { BUSY_MS, FILE_H, FILE_W, HEAD_W, NODE_H, NODE_W, type Lane, type Layout, type Step } from "../../lib/flow";
import type { ActivityKind } from "../../state/monitor";
import { baseName } from "../../lib/paths";
import { openInEditor } from "../../state/editor";

export const KIND_LABEL: Record<ActivityKind, string> = {
  prompt: "pedido",
  message: "resposta",
  command: "comando",
  edit: "edição",
  write: "gravação",
  read: "leitura",
  search: "busca",
  web: "web",
  task: "subagente",
  plan: "plano",
  tool: "ferramenta",
  error: "falha",
};

/** CLIs cujo histórico o monitor sabe ler. */
const WITH_HISTORY = new Set(["claude", "codex", "kiro", "antigravity"]);

export const clock = (ts: number) => new Date(ts).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" });

/** Grafo de nós: uma sequência de passos por agente, ligada aos arquivos. */
export function FlowGraph(props: {
  layout: Layout;
  now: number;
  selected: string | null;
  laneSelected: string | null;
  onStep: (s: Step) => void;
  onLane: (l: Lane) => void;
}) {
  const { layout, now, selected, laneSelected, onStep, onLane } = props;
  const ref = useRef<HTMLDivElement>(null);
  // Acompanha o passo mais novo enquanto o usuário não rolar para trás.
  const follow = useRef(true);
  useLayoutEffect(() => {
    const el = ref.current;
    if (el && follow.current) el.scrollLeft = el.scrollWidth;
  }, [layout]);

  return (
    <div
      className="ade-flow"
      ref={ref}
      onScroll={(e) => {
        const el = e.currentTarget;
        follow.current = el.scrollWidth - el.clientWidth - el.scrollLeft < 60;
      }}
    >
      <div className="ade-canvas" style={{ width: layout.width, height: layout.height }}>
        <svg width={layout.width} height={layout.height} aria-hidden>
          {layout.edges.map((e) => (
            <path key={e.id} className={`ade-edge ${e.kind}`} d={e.d} />
          ))}
        </svg>

        {layout.lanes.map(({ lane, height, steps, hidden }) => {
          const busy = !!lane.session && now - lane.session.last < BUSY_MS;
          return (
            <div key={lane.key} className="ade-lane" style={{ height }}>
              <button className={`ade-lane-head${laneSelected === lane.key ? " on" : ""}`} style={{ width: HEAD_W }} title={lane.title} onClick={() => onLane(lane)}>
                <span className={`cx-dot ${busy ? "running" : lane.process ? "ok" : "off"}`} />
                <AgentGlyph id={lane.agent} size={24} />
                <span className="ade-lane-text">
                  <strong>{lane.title}</strong>
                  <span>
                    {lane.cwd ? baseName(lane.cwd) : "?"}
                    {hidden > 0 && ` · +${hidden} antes`}
                  </span>
                </span>
              </button>
              {steps.length === 0 && (
                <span className="ade-lane-empty" style={{ left: HEAD_W }}>
                  {WITH_HISTORY.has(lane.agent) ? "Aguardando o primeiro pedido…" : "Este CLI não grava um histórico que a IDE leia: só o processo aparece."}
                </span>
              )}
            </div>
          );
        })}

        {layout.lanes.flatMap(({ lane, steps }) =>
          steps.map((s, i) => {
            const current = i === steps.length - 1 && !!lane.session && now - lane.session.last < BUSY_MS;
            return (
              <button
                key={s.id}
                className={`ade-node k-${s.kind}${s.failed ? " failed" : ""}${current ? " current" : ""}${selected === s.id ? " on" : ""}`}
                style={{ left: s.x, top: s.y, width: NODE_W, height: NODE_H }}
                title={s.title}
                onClick={() => onStep(s)}
              >
                <span className="ade-node-kind">
                  {s.failed ? "falhou" : KIND_LABEL[s.kind]}
                  {s.count > 1 && ` ×${s.count}`}
                  <time>{clock(s.ts)}</time>
                </span>
                <span className="ade-node-title">{s.title}</span>
              </button>
            );
          }),
        )}

        {layout.sharedY !== null && (
          <div className="ade-shared-label" style={{ top: layout.sharedY + 2 }}>
            <span>Arquivos em comum entre agentes</span>
          </div>
        )}
        {layout.files.map((f) => (
          <button
            key={f.id}
            className={`ade-file${f.edited ? " edited" : ""}${f.shared && f.edited ? " shared" : ""}`}
            style={{ left: f.x, top: f.y, width: FILE_W, height: FILE_H }}
            title={f.shared && f.edited ? `${f.path}\nEditado com mais de um agente envolvido` : f.path}
            onClick={() => openInEditor(f.path)}
          >
            {f.label}
          </button>
        ))}
      </div>
    </div>
  );
}

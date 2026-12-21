import { useEffect, useRef, useState } from "react";
import { TerminalHost, StateChip } from "../AgentSessionView";
import { AgentGlyph, Icon } from "../Icons";
import {
  addAgentNode,
  addNote,
  canvasStore,
  connect,
  disconnect,
  patchNode,
  raiseNode,
  removeNode,
  renameNode,
  restartNode,
  type CanvasNode,
} from "../../state/canvas";
import { sessionsStore } from "../../state/sessions";
import { projectStore } from "../../state/project";

const clampZoom = (z: number) => Math.min(Math.max(z, 0.3), 1.6);
const HEAD = 34;
/** Cor de destaque de cada CLI: cabeçalho do bloco, cabos e minimapa. */
const ACCENT: Record<string, string> = {
  claude: "#d97757",
  codex: "#3fbf9b",
  copilot: "#8b8bf5",
  opencode: "#d9d9de",
  kiro: "#9046ff",
  antigravity: "#4c8df6",
};
const accent = (n: CanvasNode) => (n.type === "note" ? "#d5b66a" : (ACCENT[n.agentId ?? ""] ?? "#858b94"));

/** Canvas infinito: terminais dos agentes e notas, ligados por cabos. */
export function AgentCanvas() {
  const { nodes, cables, view } = canvasStore.use((s) => s);
  const agents = sessionsStore.use((s) => s.agents);
  const root = projectStore.use((s) => s.root);
  const ref = useRef<HTMLDivElement>(null);
  /** Cabo sendo puxado: nó de origem e ponta solta (coordenadas do plano). */
  const [pulling, setPulling] = useState<{ from: string; x: number; y: number } | null>(null);

  const toPlane = (clientX: number, clientY: number) => {
    const r = ref.current!.getBoundingClientRect();
    const v = canvasStore.get().view;
    return { x: (clientX - r.left - v.x) / v.zoom, y: (clientY - r.top - v.y) / v.zoom };
  };

  const zoomAt = (zoom: number, px: number, py: number) => {
    const v = canvasStore.get().view;
    const z = clampZoom(zoom);
    canvasStore.set({ view: { zoom: z, x: px - ((px - v.x) / v.zoom) * z, y: py - ((py - v.y) / v.zoom) * z } });
  };
  const zoomButton = (factor: number) => zoomAt(view.zoom * factor, ref.current!.clientWidth / 2, ref.current!.clientHeight / 2);

  // Roda: move o plano (fora dos blocos); com Ctrl, aproxima no ponteiro.
  useEffect(() => {
    const el = ref.current!;
    const onWheel = (e: WheelEvent) => {
      const v = canvasStore.get().view;
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        e.stopPropagation();
        const r = el.getBoundingClientRect();
        zoomAt(v.zoom * Math.exp(-e.deltaY * 0.0015), e.clientX - r.left, e.clientY - r.top);
      } else if (!(e.target as Element).closest(".cv-node")) {
        e.preventDefault();
        canvasStore.set({ view: { ...v, x: v.x - e.deltaX, y: v.y - e.deltaY } });
      }
    };
    el.addEventListener("wheel", onWheel, { passive: false, capture: true });
    return () => el.removeEventListener("wheel", onWheel, { capture: true });
  }, []);

  useEffect(() => {
    if (!pulling) return;
    const move = (e: PointerEvent) => setPulling((p) => p && { ...p, ...toPlane(e.clientX, e.clientY) });
    // Soltar sobre outro nó liga; clicar na origem e depois no destino também.
    const up = (e: PointerEvent) => {
      const target = (e.target as Element).closest<HTMLElement>(".cv-node")?.dataset.id;
      if (target === pulling.from) return;
      if (target) connect(pulling.from, target);
      setPulling(null);
    };
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setPulling(null);
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up, true);
    window.addEventListener("keydown", esc);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up, true);
      window.removeEventListener("keydown", esc);
    };
  }, [pulling?.from]); // eslint-disable-line react-hooks/exhaustive-deps

  /** Arrasta `dx, dy` (em pixels do plano) enquanto o botão estiver apertado. */
  const drag = (e: React.PointerEvent, move: (dx: number, dy: number) => void) => {
    if (e.button !== 0) return;
    e.preventDefault();
    const [sx, sy, zoom] = [e.clientX, e.clientY, canvasStore.get().view.zoom];
    const onMove = (ev: PointerEvent) => move((ev.clientX - sx) / zoom, (ev.clientY - sy) / zoom);
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const pan = (e: React.PointerEvent) => {
    if ((e.target as Element).closest(".cv-node, .cv-cut")) return;
    const v = canvasStore.get().view;
    drag(e, (dx, dy) => canvasStore.set({ view: { ...v, x: v.x + dx * v.zoom, y: v.y + dy * v.zoom } }));
  };

  /** Posição livre perto do canto visível, em cascata. */
  const spot = () => {
    const p = toPlane(ref.current!.getBoundingClientRect().left + 60, ref.current!.getBoundingClientRect().top + 60);
    const k = nodes.length % 6;
    return [Math.round(p.x + k * 36), Math.round(p.y + k * 36)] as const;
  };

  /** 100% e centralizado: a seleção de texto no terminal só é exata sem zoom. */
  const focusNode = (n: CanvasNode) => {
    const el = ref.current!;
    canvasStore.set({ view: { zoom: 1, x: Math.round(el.clientWidth / 2 - n.x - n.w / 2), y: Math.round(Math.max(el.clientHeight / 2 - n.y - n.h / 2, 16 - n.y)) } });
  };

  /** Ponto da borda onde o cabo encaixa: o lado mais próximo do outro nó. */
  const anchor = (n: CanvasNode, towards: number) => {
    const right = towards > n.x + n.w / 2;
    return { x: right ? n.x + n.w : n.x, y: n.y + HEAD / 2, dir: right ? 1 : -1 };
  };
  const rope = (a: { x: number; y: number; dir: number }, b: { x: number; y: number; dir: number }) => {
    const reach = Math.max(Math.abs(b.x - a.x) / 2, 60);
    const sag = 50;
    return `M${a.x} ${a.y}C${a.x + a.dir * reach} ${a.y + sag} ${b.x + b.dir * reach} ${b.y + sag} ${b.x} ${b.y}`;
  };

  const byId = new Map(nodes.map((n) => [n.id, n]));
  const launchable = agents.filter((a) => a.path);

  return (
    <div
      ref={ref}
      className={`cv${pulling ? " pulling" : ""}`}
      style={{ backgroundPosition: `${view.x}px ${view.y}px`, backgroundSize: `${24 * view.zoom}px ${24 * view.zoom}px` }}
      onPointerDown={pan}
    >
      <div className="cv-plane" style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.zoom})` }}>
        {/* A ordem do DOM fica estável (terminais não remontam); a pilha é o zIndex. */}
        {nodes
          .map((n, z) => ({ n, z }))
          .sort((a, b) => a.n.id.localeCompare(b.n.id))
          .map(({ n, z }) => (
            <Node key={n.id} node={n} z={z + 1} onDrag={drag} onFocus={() => focusNode(n)} onPull={(x, y) => setPulling({ from: n.id, ...toPlane(x, y) })} />
          ))}

        <svg className="cv-cables" style={{ zIndex: nodes.length + 1 }}>
          {cables.map((c) => {
            const [from, to] = [byId.get(c.a), byId.get(c.b)];
            if (!from || !to) return null;
            const a = anchor(from, to.x + to.w / 2);
            const b = anchor(to, from.x + from.w / 2);
            return (
              <g key={c.id}>
                <path className="cv-cable" style={{ stroke: accent(from.type === "term" ? from : to) }} d={rope(a, b)} />
                <circle className="cv-plug" style={{ fill: accent(from) }} cx={a.x} cy={a.y} r="4" />
                <circle className="cv-plug" style={{ fill: accent(to) }} cx={b.x} cy={b.y} r="4" />
                <g className="cv-cut" role="button" aria-label={`Cortar o cabo entre ${from.title} e ${to.title}`} transform={`translate(${(a.x + b.x) / 2 + ((a.dir + b.dir) * Math.max(Math.abs(b.x - a.x) / 2, 60) * 3) / 8},${(a.y + b.y) / 2 + 37})`} onClick={() => disconnect(c.id)}>
                  <circle r="9" />
                  <path d="M-3 -3L3 3M3 -3L-3 3" />
                </g>
              </g>
            );
          })}
          {pulling && byId.get(pulling.from) && (
            <path className="cv-cable loose" d={rope(anchor(byId.get(pulling.from)!, pulling.x), { x: pulling.x, y: pulling.y, dir: 0 })} />
          )}
        </svg>
      </div>

      <div className="cv-toolbar glass-strong" onPointerDown={(e) => e.stopPropagation()}>
        {launchable.map((a) => (
          <button key={a.id} title={root ? `Novo terminal: ${a.name}` : "Abra um projeto"} disabled={!root} onClick={() => addAgentNode(a, ...spot())}>
            <AgentGlyph id={a.id} size={20} />
            {a.name}
          </button>
        ))}
        <button title="Nova nota" disabled={!root} onClick={() => addNote(...spot())}>
          <Icon name="file" size={14} />
          Nota
        </button>
      </div>

      {nodes.length > 0 && <Minimap nodes={nodes} view={view} size={ref.current} />}

      <div className="cv-zoom glass-strong" onPointerDown={(e) => e.stopPropagation()}>
        <button title="Afastar" onClick={() => zoomButton(1 / 1.2)}>
          <Icon name="minimize" size={13} />
        </button>
        <button title="Voltar a 100%" onClick={() => zoomButton(1 / view.zoom)}>
          {Math.round(view.zoom * 100)}%
        </button>
        <button title="Aproximar" onClick={() => zoomButton(1.2)}>
          <Icon name="plus" size={13} />
        </button>
      </div>

      {!nodes.length && (
        <p className="cv-hint muted">
          {root ? "Abra terminais de agentes e notas pela barra acima. Puxe um cabo entre blocos para organizar quem trabalha com o quê." : "Abra um projeto para usar o canvas."}
        </p>
      )}
    </div>
  );
}

/** Visão geral; clicar leva o centro da tela até o ponto. */
function Minimap({ nodes, view, size }: { nodes: CanvasNode[]; view: { x: number; y: number; zoom: number }; size: HTMLDivElement | null }) {
  const [w, h] = [size?.clientWidth ?? 800, size?.clientHeight ?? 600];
  const seen = { x: -view.x / view.zoom, y: -view.y / view.zoom, w: w / view.zoom, h: h / view.zoom };
  const boxes = [...nodes, seen];
  const x = Math.min(...boxes.map((b) => b.x)) - 40;
  const y = Math.min(...boxes.map((b) => b.y)) - 40;
  const bw = Math.max(...boxes.map((b) => b.x + b.w)) + 40 - x;
  const bh = Math.max(...boxes.map((b) => b.y + b.h)) + 40 - y;
  return (
    <svg
      className="cv-map glass-strong"
      viewBox={`${x} ${y} ${bw} ${bh}`}
      aria-label="Minimapa"
      onPointerDown={(e) => {
        e.stopPropagation();
        const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(e.currentTarget.getScreenCTM()!.inverse());
        canvasStore.set({ view: { ...view, x: w / 2 - p.x * view.zoom, y: h / 2 - p.y * view.zoom } });
      }}
    >
      {nodes.map((n) => (
        <rect key={n.id} x={n.x} y={n.y} width={n.w} height={n.h} rx="14" fill={accent(n)} opacity="0.55" />
      ))}
      <rect className="cv-map-view" x={seen.x} y={seen.y} width={seen.w} height={seen.h} rx="10" />
    </svg>
  );
}

function Node(props: {
  node: CanvasNode;
  z: number;
  onDrag: (e: React.PointerEvent, move: (dx: number, dy: number) => void) => void;
  onFocus: () => void;
  onPull: (clientX: number, clientY: number) => void;
}) {
  const { node: n, z, onDrag, onFocus, onPull } = props;
  const session = sessionsStore.use((s) => s.sessions.find((x) => x.id === n.sessionId));
  const [renaming, setRenaming] = useState(false);
  const term = n.type === "term";

  return (
    <article className={`cv-node ${n.type}`} data-id={n.id} style={{ left: n.x, top: n.y, width: n.w, height: n.h, zIndex: z, ["--accent" as string]: accent(n) }} onPointerDownCapture={() => raiseNode(n.id)}>
      <header
        style={{ height: HEAD }}
        onPointerDown={(e) => !(e.target as Element).closest("button, input") && onDrag(e, (dx, dy) => patchNode(n.id, { x: n.x + dx, y: n.y + dy }))}
        onDoubleClick={(e) => !(e.target as Element).closest("button, input, strong") && onFocus()}
      >
        {term ? <AgentGlyph id={n.agentId ?? ""} size={20} /> : <Icon name="file" size={14} />}
        {renaming ? (
          <input
            autoFocus
            defaultValue={n.title}
            aria-label="Nome do bloco"
            onBlur={(e) => {
              renameNode(n.id, e.target.value);
              setRenaming(false);
            }}
            onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        ) : (
          <strong title="Clique duplo para renomear" onDoubleClick={() => setRenaming(true)}>
            {n.title}
          </strong>
        )}
        {session && <StateChip state={session.state} code={session.exitCode} />}
        <span className="spacer" />
        <button
          className="icon-btn cv-port"
          title="Puxar um cabo até outro bloco"
          onPointerDown={(e) => {
            e.stopPropagation();
            onPull(e.clientX, e.clientY);
          }}
        >
          <Icon name="target" size={13} />
        </button>
        <button className="icon-btn" title="Remover do canvas" onClick={() => void removeNode(n)}>
          <Icon name="close" size={13} />
        </button>
      </header>

      {!term ? (
        <textarea aria-label={n.title} spellCheck={false} placeholder="Escreva aqui…" value={n.text ?? ""} onChange={(e) => patchNode(n.id, { text: e.target.value })} />
      ) : session ? (
        <TerminalHost key={session.id} id={session.id} />
      ) : (
        <div className="cv-stopped">
          <p className="muted">Sessão encerrada.</p>
          <button className="btn btn-sm" onClick={() => restartNode(n)}>
            Iniciar de novo
          </button>
        </div>
      )}

      <span
        className="cv-resize"
        onPointerDown={(e) => onDrag(e, (dx, dy) => patchNode(n.id, { w: Math.max(n.w + dx, 260), h: Math.max(n.h + dy, 140) }))}
      />
    </article>
  );
}

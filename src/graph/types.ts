// Modelo interno do grafo (convertido pelo backend a partir do graph.json do Graphify).

export interface GraphNode {
  id: string;
  label: string;
  community: number | null;
  fileType: string | null;
  sourceFile: string | null;
  sourceLocation: string | null;
}

export interface GraphEdge {
  /** Índice em `nodes`. */
  source: number;
  target: number;
  relation: string | null;
}

export interface GraphData {
  nodes: GraphNode[];
  edges: GraphEdge[];
}

/**
 * Os dois grafos produzem a mesma cena: mesmos nós, comunidades e arestas, na
 * mesma ordem. Rótulos, posições no código e tipos de relação não são desenhados.
 */
export function sameLayout(a: GraphData, b: GraphData): boolean {
  return (
    a.nodes.length === b.nodes.length &&
    a.edges.length === b.edges.length &&
    a.nodes.every((n, i) => {
      const m = b.nodes[i];
      return n.id === m.id && n.community === m.community && n.fileType === m.fileType;
    }) &&
    a.edges.every((e, i) => e.source === b.edges[i].source && e.target === b.edges[i].target)
  );
}

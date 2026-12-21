// Atlas WebGL com os logos de linguagem (ver src/lib/fileIcons.ts). O shader
// dos nós amostra o atlas pelo índice `aIcon`, mostrando o logo quando o nó
// fica grande o bastante na tela.
import * as THREE from "three";
import { ICONS } from "../lib/fileIcons";

export { iconIndexFor } from "../lib/fileIcons";

export const ATLAS_GRID = 10; // 10x10 células
const CELL = 64;

if (ICONS.length > ATLAS_GRID * ATLAS_GRID) throw new Error("atlas de ícones cheio");

let atlas: THREE.CanvasTexture | null = null;

/** Atlas compartilhado com todos os logos (criado sob demanda). */
export function getIconAtlas(): THREE.CanvasTexture {
  if (atlas) return atlas;
  const size = ATLAS_GRID * CELL;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  const PAD = 6;
  const inner = CELL - PAD * 2;
  ICONS.forEach((def, i) => {
    const ox = (i % ATLAS_GRID) * CELL + PAD;
    const oy = Math.floor(i / ATLAS_GRID) * CELL + PAD;
    ctx.fillStyle = def.color;
    if (def.path) {
      ctx.save();
      ctx.translate(ox, oy);
      ctx.scale(inner / 24, inner / 24);
      ctx.fill(new Path2D(def.path));
      ctx.restore();
    } else if (def.text) {
      ctx.font = `700 ${Math.round(inner * 0.78)}px "Inter Variable", Inter, system-ui, sans-serif`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      ctx.fillText(def.text, ox + inner / 2, oy + inner / 2 + 2);
    }
  });
  atlas = new THREE.CanvasTexture(canvas);
  atlas.flipY = false; // v=0 no topo, como gl_PointCoord
  atlas.generateMipmaps = true;
  atlas.minFilter = THREE.LinearMipmapLinearFilter;
  atlas.magFilter = THREE.LinearFilter;
  atlas.anisotropy = 4;
  return atlas;
}

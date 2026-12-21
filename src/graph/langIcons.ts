// Ícones de linguagem para os nós do grafo.
//
// Os logos vêm do pacote `simple-icons` (CC0) e são desenhados uma única vez
// num atlas (CanvasTexture). O shader dos nós amostra o atlas pelo índice
// `aIcon`, mostrando o logo quando o nó fica grande o bastante na tela.
// Cores de marca muito escuras são clareadas para ler sobre o fundo Obsidian.
import * as THREE from "three";
import {
  siC,
  siClojure,
  siCmake,
  siCplusplus,
  siCss,
  siDart,
  siDocker,
  siElixir,
  siGnubash,
  siGo,
  siGraphql,
  siHaskell,
  siHtml5,
  siJavascript,
  siJson,
  siKotlin,
  siLua,
  siMarkdown,
  siOpenjdk,
  siPhp,
  siPython,
  siReact,
  siRuby,
  siRust,
  siSass,
  siScala,
  siSqlite,
  siSvelte,
  siSwift,
  siTerraform,
  siToml,
  siTypescript,
  siVuedotjs,
  siYaml,
  siZig,
  siLess,
  siGradle,
  siGit,
  siNpm,
  siErlang,
  siJulia,
  siPerl,
  siR,
  siOcaml,
  siNim,
  siSolidity,
  siWebassembly,
  siLatex,
  siAstro,
  siPrisma,
  siArduino,
  siFortran,
  siD,
  siCrystal,
  siGleam,
  siElm,
  siCoffeescript,
  siJupyter,
  siHandlebarsdotjs,
  siPug,
  siFsharp,
  siDotnet,
  siXml,
  siMake,
  siVim,
  siOdin,
  siRacket,
} from "simple-icons";

interface IconDef {
  /** Path SVG em viewBox 24x24 (ou `text` para glifos desenhados como texto). */
  path?: string;
  text?: string;
  color: string;
  exts: string[];
  /** Nomes de arquivo inteiros (ex.: Dockerfile). */
  names?: string[];
}

const ICONS: IconDef[] = [
  { path: siTypescript.path, color: "#3A8EE0", exts: ["ts", "mts", "cts"] },
  { path: siJavascript.path, color: "#F7DF1E", exts: ["js", "mjs", "cjs"] },
  { path: siReact.path, color: "#61DAFB", exts: ["tsx", "jsx"] },
  { path: siRust.path, color: "#E8A27C", exts: ["rs"] },
  { path: siPython.path, color: "#4B8BBE", exts: ["py", "pyw", "pyi"] },
  { path: siDart.path, color: "#40C4FF", exts: ["dart"] },
  { path: siHtml5.path, color: "#F2653A", exts: ["html", "htm"] },
  { path: siCss.path, color: "#9A6BDB", exts: ["css"] },
  { path: siSass.path, color: "#CC6699", exts: ["scss", "sass"] },
  { text: "C#", color: "#B070C8", exts: ["cs", "csx"] },
  { path: siOpenjdk.path, color: "#F0932B", exts: ["java"] },
  { path: siKotlin.path, color: "#9B7BFF", exts: ["kt", "kts"] },
  { path: siMarkdown.path, color: "#E6EDF3", exts: ["md", "mdx", "markdown"] },
  { path: siPhp.path, color: "#8F93CE", exts: ["php"] },
  { path: siC.path, color: "#A8B9CC", exts: ["c", "h"] },
  { path: siCplusplus.path, color: "#3B9AE1", exts: ["cpp", "cc", "cxx", "hpp", "hh", "hxx"] },
  { path: siZig.path, color: "#F7A41D", exts: ["zig"] },
  { path: siGo.path, color: "#00ADD8", exts: ["go"] },
  { path: siRuby.path, color: "#E0484A", exts: ["rb", "rake", "gemspec"] },
  { path: siSwift.path, color: "#F05138", exts: ["swift"] },
  { path: siLua.path, color: "#6C8CF0", exts: ["lua"] },
  { path: siGnubash.path, color: "#6FCB5B", exts: ["sh", "bash", "zsh"] },
  { path: siJson.path, color: "#CBCB41", exts: ["json", "jsonc"] },
  { path: siYaml.path, color: "#E5484D", exts: ["yaml", "yml"] },
  { path: siToml.path, color: "#D0673A", exts: ["toml"] },
  { path: siSqlite.path, color: "#1BA0E0", exts: ["sql"] },
  { path: siSvelte.path, color: "#FF3E00", exts: ["svelte"] },
  { path: siVuedotjs.path, color: "#4FC08D", exts: ["vue"] },
  { path: siElixir.path, color: "#A56BD6", exts: ["ex", "exs"] },
  { path: siHaskell.path, color: "#8F7BC0", exts: ["hs"] },
  { path: siScala.path, color: "#E04B4B", exts: ["scala", "sc"] },
  { path: siClojure.path, color: "#6A93E8", exts: ["clj", "cljs", "cljc"] },
  { path: siGraphql.path, color: "#E10098", exts: ["graphql", "gql"] },
  { path: siCmake.path, color: "#4C9CE0", exts: ["cmake"], names: ["cmakelists.txt"] },
  { path: siTerraform.path, color: "#9B6BE8", exts: ["tf", "tfvars"] },
  { path: siDocker.path, color: "#4C8DFF", exts: [], names: ["dockerfile"] },
  { path: siLess.path, color: "#4D7FCC", exts: ["less"] },
  { path: siGradle.path, color: "#5FB3C8", exts: ["gradle"] },
  { path: siGit.path, color: "#F2603F", exts: [], names: [".gitignore", ".gitattributes", ".gitmodules"] },
  { path: siNpm.path, color: "#E0504F", exts: [], names: ["package.json", "package-lock.json", ".npmrc"] },
  { path: siErlang.path, color: "#E04868", exts: ["erl", "hrl"] },
  { path: siJulia.path, color: "#B47CCF", exts: ["jl"] },
  { path: siPerl.path, color: "#39A5D0", exts: ["pl", "pm"] },
  { path: siR.path, color: "#4C8EE0", exts: ["r"] },
  { path: siOcaml.path, color: "#F08040", exts: ["ml", "mli"] },
  { path: siNim.path, color: "#FFE953", exts: ["nim"] },
  { path: siSolidity.path, color: "#9AA5B1", exts: ["sol"] },
  { path: siWebassembly.path, color: "#8A78FF", exts: ["wasm", "wat"] },
  { path: siLatex.path, color: "#2BB3B3", exts: ["tex", "sty"] },
  { path: siAstro.path, color: "#C26BF0", exts: ["astro"] },
  { path: siPrisma.path, color: "#6C85B8", exts: ["prisma"] },
  { path: siArduino.path, color: "#1BB5BE", exts: ["ino"] },
  { path: siFortran.path, color: "#A07CC8", exts: ["f90", "f95", "f03", "f"] },
  { path: siD.path, color: "#E0564E", exts: ["d"] },
  { path: siCrystal.path, color: "#E6EDF3", exts: ["cr"] },
  { path: siGleam.path, color: "#FFAFF3", exts: ["gleam"] },
  { path: siElm.path, color: "#3BB0EE", exts: ["elm"] },
  { path: siCoffeescript.path, color: "#B88A6A", exts: ["coffee"] },
  { path: siJupyter.path, color: "#F37626", exts: ["ipynb"] },
  { path: siHandlebarsdotjs.path, color: "#F0772B", exts: ["hbs", "handlebars"] },
  { path: siPug.path, color: "#D08A78", exts: ["pug", "jade"] },
  { path: siFsharp.path, color: "#4FA5D8", exts: ["fs", "fsx", "fsi"] },
  { path: siDotnet.path, color: "#8466EE", exts: ["csproj", "fsproj", "vbproj", "sln"] },
  { path: siXml.path, color: "#3B8FD6", exts: ["xml", "xsd", "xsl", "xslt"] },
  { path: siMake.path, color: "#A05CE8", exts: ["mk"], names: ["makefile"] },
  { path: siVim.path, color: "#2FBF5B", exts: ["vim"] },
  { path: siOdin.path, color: "#5B9BE8", exts: ["odin"] },
  { path: siRacket.path, color: "#E0484F", exts: ["rkt"] },
];

const BY_EXT = new Map<string, number>();
const BY_NAME = new Map<string, number>();
ICONS.forEach((def, i) => {
  for (const e of def.exts) BY_EXT.set(e, i);
  for (const n of def.names ?? []) BY_NAME.set(n, i);
});

/** Índice do ícone para um arquivo (ou -1 se não houver). */
export function iconIndexFor(sourceFile: string | null): number {
  if (!sourceFile) return -1;
  const base = sourceFile.replace(/\\/g, "/").split("/").pop()!.toLowerCase();
  const byName = BY_NAME.get(base);
  if (byName !== undefined) return byName;
  const dot = base.lastIndexOf(".");
  if (dot < 0) return -1;
  return BY_EXT.get(base.slice(dot + 1)) ?? -1;
}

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
